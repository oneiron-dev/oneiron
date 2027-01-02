//! All list plans share the same place, visibility checks, tie breaks and final document reads.

use super::{Act, WALK_PAGE, read, writer_facet};
use crate::body::note::{Note, ROW_KINDS};
use crate::forms::{ListArgs, ListOrder, NoteSeen};
use crate::leans_on::{PROJECT_READ_PARENT_CHAIN, START_BOOKKEEPING_TAGS};
use crate::note_kinds::Level;
use crate::note_lifecycle::place_at_or_above;
use crate::{keys, kinds};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, Filter, Newest, NewestEntry, Seen, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::{ActInput, Answer, InnerCall};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet, VecDeque};

#[derive(serde::Deserialize)]
struct ParentChainRead {
    ancestors: Vec<(u32, Place)>,
}

fn ancestor_project_places(act: &Act) -> Vec<Place> {
    let Axis::One(project) = act.cx.place.project else {
        return Vec::new();
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&project).expect("an id encodes"),
        ..ActInput::default()
    };
    match act
        .core
        .call_verb(&PROJECT_READ_PARENT_CHAIN, &frame.encode())
    {
        InnerCall::Done(output) => postcard::from_bytes::<ParentChainRead>(&output)
            .map(|chain| {
                chain
                    .ancestors
                    .into_iter()
                    .map(|(_, place)| place)
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

struct Listing<'a> {
    act: &'a Act<'a>,
    args: ListArgs,
    ancestors: Option<Vec<Place>>,
    count: usize,
}

pub fn list(act: &Act, args: ListArgs) -> Result<Answer, Refusal> {
    let most = act.setting_count(&keys::LIST_COUNT_MAX);
    let asked = match (args.count, args.since) {
        (Some(count), _) => count as usize,
        (None, Some(_)) => most,
        (None, None) => act.setting_count(&keys::LIST_COUNT_DEFAULT),
    };
    let listing = Listing {
        act,
        count: asked.min(most).min(u32::MAX as usize),
        ancestors: args.include_above.then(|| ancestor_project_places(act)),
        args,
    };
    let mut seen = match listing.indexed()? {
        Some(rows) => rows,
        None => listing.rows()?,
    };
    seen.sort_by_key(|n| (Reverse(listing.moment(n)), Reverse(n.written), n.note));
    seen.truncate(listing.count);
    // A note listed by its edit had its head read then ([`Listing::listed`]).
    for note in seen.iter_mut().filter(|note| note.version.is_none()) {
        act.read_head(note);
    }
    read(&seen)
}

impl Listing<'_> {
    fn by_edit(&self) -> bool {
        self.args.order == Some(ListOrder::Edited)
    }

    fn moment(&self, note: &NoteSeen) -> Moment {
        if self.by_edit() {
            note.edited
        } else {
            note.written
        }
    }

    fn place(&self) -> Place {
        let here = self.act.cx.place;
        if self.ancestors.is_some() {
            Place::whole_world(here.world)
        } else {
            here
        }
    }

    fn note(&self, row: Seen) -> Option<Note> {
        match &self.ancestors {
            Some(above) => self.act.note_at_or_above(&row.key, row.row, above),
            None => self.act.note_from(&row.key, row.row),
        }
    }

    fn kinds(&self) -> &'static [Name] {
        const PUBLIC: &[Name] = &[kinds::NOTE];
        const ALL: &[Name] = &ROW_KINDS;
        if self.args.exclude_writer_only == Some(true) {
            PUBLIC
        } else {
            ALL
        }
    }

    // A start bookkeeping note must be requested by one of its bookkeeping tags.
    fn matches_tags(&self, note: &Note) -> bool {
        if let Some(tag) = self.args.tag.as_deref() {
            if !note.tag_names().any(|t| t == tag) {
                return false;
            }
            if START_BOOKKEEPING_TAGS.contains(&tag) {
                return true;
            }
        }
        !note
            .tag_names()
            .any(|t| START_BOOKKEEPING_TAGS.contains(&t))
    }

    fn visible(&self, note: &Note) -> Result<Option<NoteSeen>, Refusal> {
        let args = &self.args;
        let kind = args.kind.as_deref();
        if kind.is_some_and(|kind| note.kind() != kind)
            || !self.matches_tags(note)
            || args
                .about
                .is_some_and(|id| !note.targets().any(|target| target == id))
        {
            return Ok(None);
        }
        let level = self.act.try_level_of(note)?;
        let locked = level == Level::WriterOnly;
        if (args.exclude_writer_only == Some(true) && locked)
            || !self.act.level_admits_reader(level, note, kind)
        {
            return Ok(None);
        }
        let (status, approval) = self.act.seal_info(note.id);
        Ok(
            (!args.approved_only || approval.is_some())
                .then(|| note.seen(status, approval, locked)),
        )
    }

    fn listed(&self, note: &Note) -> Result<Option<NoteSeen>, Refusal> {
        let Some(mut seen) = self.visible(note)? else {
            return Ok(None);
        };
        if self.by_edit() || self.args.since.is_some() {
            self.act.read_head(&mut seen);
        }
        Ok(self
            .args
            .since
            .is_none_or(|since| seen.edited >= since)
            .then_some(seen))
    }

    fn collect(&self, rows: Vec<Seen>) -> Result<Vec<NoteSeen>, Refusal> {
        rows.into_iter()
            .filter_map(|row| self.note(row))
            .filter_map(|note| self.listed(&note).transpose())
            .collect()
    }

    fn rows(&self) -> Result<Vec<NoteSeen>, Refusal> {
        let filter = Filter {
            kinds: self.kinds().to_vec(),
            inside: Some(self.place()),
            written: Window::ALWAYS,
        };
        let memory = self.act.core.memory();
        let view = self.act.view;
        // Apply the same place and row-kind limits before the Gate records any served rows.
        let indexed = match (self.args.about, self.args.since, &self.ancestors) {
            (Some(id), None, None) => memory.read_entities_about(view, id, &filter, 0),
            _ => None,
        };
        self.collect(indexed.unwrap_or_else(|| memory.read_rows(view, &TABLE_ENTITY, &filter, 0)))
    }

    fn indexed(&self) -> Result<Option<Vec<NoteSeen>>, Refusal> {
        if self.args.about.is_some() {
            return Ok(None);
        }
        if let Some(since) = self.args.since {
            return if self.args.tag.is_none() && self.ancestors.is_none() {
                self.since(since)
            } else {
                Ok(None)
            };
        }
        let facet = match self.args.tag.as_deref() {
            Some(tag) if tag.is_empty() || tag.contains(['\n', '\r', '\0']) => return Ok(None),
            Some(tag) => Some(format!("\u{2}{tag}")),
            None => self.args.kind.clone(),
        };
        let facets = match &facet {
            Some(name) => vec![name.clone()],
            None => {
                let mut names = vec![format!("\u{1}{}", kinds::NOTE)];
                if self.args.exclude_writer_only != Some(true) {
                    names.push(writer_facet(self.act));
                }
                names
            }
        };
        match self.merge(facets)? {
            None if self.ancestors.is_none() => self.by_order(facet.unwrap_or_default()),
            rows => Ok(rows),
        }
    }

    // Memory positions bound the newest visible edit from above. Walk through all ties at
    // the cutoff, since a tie can displace the last result by written time or note id.
    fn merge(&self, facets: Vec<String>) -> Result<Option<Vec<NoteSeen>>, Refusal> {
        if self.count == 0 {
            return Ok(Some(Vec::new()));
        }
        let place = self.place();
        let edited = self.by_edit();
        let admits = |at: &Place| {
            self.ancestors
                .as_ref()
                .is_none_or(|above| place_at_or_above(&self.act.cx.place, at, above))
        };
        let mut walks: Vec<_> = facets
            .into_iter()
            .map(|facet| FacetWalk {
                at: Newest {
                    place,
                    facet,
                    edited,
                },
                after: None,
                page: VecDeque::new(),
                ended: false,
            })
            .collect();
        let mut seen = Vec::new();
        let mut taken = HashSet::new();
        let mut newest = BinaryHeap::with_capacity(self.count.min(1024));
        loop {
            for (i, walk) in walks.iter_mut().enumerate() {
                if walk
                    .fill(self.act, self.count - newest.len(), i > 0, &admits)
                    .is_none()
                {
                    return Ok(None);
                }
            }
            let next = walks
                .iter_mut()
                .filter(|walk| !walk.page.is_empty())
                .min_by(|a, b| a.page[0].position.cmp(&b.page[0].position));
            let Some(entry) = next.and_then(|walk| walk.page.pop_front()) else {
                if walks.iter().all(|walk| walk.ended) {
                    break;
                }
                continue;
            };
            if newest.len() == self.count
                && let Some(Reverse(last)) = newest.peek()
                && moment_of_position(&entry.position).is_some_and(|next| next < *last)
            {
                break;
            }
            let Some(note) = self.note(entry.seen).filter(|note| taken.insert(note.id)) else {
                continue;
            };
            if let Some(listed) = self.listed(&note)? {
                let moment = self.moment(&listed);
                if newest.len() < self.count {
                    newest.push(Reverse(moment));
                } else if let Some(mut last) = newest.peek_mut()
                    && moment > last.0
                {
                    *last = Reverse(moment);
                }
                seen.push(listed);
            }
        }
        Ok(Some(seen))
    }

    // Older Memory implementations can page one order without returning positions.
    fn by_order(&self, facet: String) -> Result<Option<Vec<NoteSeen>>, Refusal> {
        let at = Newest {
            place: self.place(),
            facet,
            edited: self.by_edit(),
        };
        let page = self.count.clamp(1, WALK_PAGE);
        let mut seen = Vec::new();
        let mut after = None;
        while seen.len() < self.count {
            let Some((rows, next)) =
                self.act
                    .core
                    .memory()
                    .newest(self.act.view, &at, after.as_deref(), page)
            else {
                return Ok(None);
            };
            seen.extend(self.collect(rows)?);
            after = next;
            if after.is_none() {
                break;
            }
        }
        Ok(Some(seen))
    }

    // With written order the oldest edit may belong to the newest note. Only edited
    // order permits cutting each row kind to count before combining the two.
    fn since(&self, since: Moment) -> Result<Option<Vec<NoteSeen>>, Refusal> {
        let memory = self.act.core.memory();
        let view = self.act.view;
        let mut seen = Vec::new();
        let mut taken = HashSet::new();
        for kind in self.kinds() {
            let at = Newest {
                place: self.place(),
                facet: format!("\u{1}{kind}"),
                edited: true,
            };
            let mut after = None;
            let before = seen.len();
            'pages: while !self.by_edit() || seen.len() - before < self.count {
                let Some((rows, next)) = memory.newest(view, &at, after.as_deref(), 16) else {
                    return Ok(None);
                };
                for row in rows {
                    let Some(note) = self.note(row) else { continue };
                    let edit = memory.document_edited(view, EntityId(note.id));
                    if note.row.stamp.when < since && edit.is_none_or(|(at, _)| at < since) {
                        break 'pages;
                    }
                    if taken.insert(note.id)
                        && let Some(mut listed) = self.visible(&note)?
                    {
                        listed.record_edit(edit);
                        seen.push(listed);
                    }
                }
                after = next;
                if after.is_none() {
                    break;
                }
            }
        }
        Ok(Some(seen))
    }
}

struct FacetWalk {
    at: Newest,
    after: Option<Vec<u8>>,
    page: VecDeque<NewestEntry>,
    ended: bool,
}

impl FacetWalk {
    fn fill(
        &mut self,
        act: &Act,
        left: usize,
        secondary: bool,
        admits: &dyn Fn(&Place) -> bool,
    ) -> Option<()> {
        if self.page.is_empty() && !self.ended {
            let take = if left == 0 {
                1
            } else if secondary && self.after.is_none() {
                left.min(8)
            } else {
                left.clamp(8, WALK_PAGE)
            };
            let (page, next) = act.core.memory().newest_entries(
                act.view,
                &self.at,
                self.after.as_deref(),
                take,
                admits,
            )?;
            self.page.extend(page);
            self.ended = next.is_none();
            self.after = next;
        }
        Some(())
    }
}

fn moment_of_position(position: &[u8]) -> Option<Moment> {
    let bytes: [u8; 8] = position.get(..8)?.try_into().ok()?;
    Some(Moment(u64::MAX - u64::from_be_bytes(bytes)))
}
