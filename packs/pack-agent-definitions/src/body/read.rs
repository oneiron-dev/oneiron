//! The reads: get, list, made_from and seat_of, and what every entry of the pack reads a definition by ([`Reads`]).
//! A definition may also be read from an enclosing place, but only through the call's view.

use super::admit::made_key;
use super::document::{
    self, Exact, Sheet, VersionRow, document_key, is_in, labels_id, line_of, together,
};
use super::projection::Fit;
use super::resolve::content_of;
use super::{
    AgentDefinitionsBody, MadeRow, StateRow, answering, labels_in, legacy, no_such_definition,
    state_key, stored, version_id, version_key,
};
use crate::declaration::DEFAULT_SEAT;
use crate::definition_forms::{ListInput, selector};
use crate::forms::{
    DefinitionListed, DefinitionSeen, GetArgs, MadeFromArgs, MadeSeen, SeatOf, SeatOfArgs,
    VersionRef,
};
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::definition::{self as shared, Cut, DefinitionError, DefinitionReader};
use core_pack_api::rows::memory::{MemoryCalls, read_entity};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeMap;

/// Compare each visible row to the original call, never to a wider place reached along a chain.
fn is_at_or_enclosing(row_place: Place, call_place: Place) -> bool {
    row_place.is_inside(&call_place) || call_place.is_inside(&row_place)
}

/// The reads of one call. A row out of reach reads as one that is not there.
#[derive(Clone, Copy)]
pub(super) struct Reads<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub memory: &'a dyn MemoryCalls,
}

/// A definition as the call may see it: its state, and the row of each save.
pub(super) struct Stands {
    pub state: StateRow,
    pub place: Place,
    /// What a batch expects of the state row for it to be as read.
    pub revision: Id,
    /// By label, then by their own ids: in one order on every machine.
    saves: Vec<(Id, VersionRow)>,
}

impl Stands {
    /// The newest version's number. The state row alone does not tell it: a save writes none, for of two that machines
    /// write apart one alone would stand.
    pub(super) fn newest(&self) -> u32 {
        let saved = self.saves.last().map_or(0, |(_, save)| save.made.version);
        saved.max(self.state.newest)
    }

    /// Switched on, and no save has stopped it since that whoever switched it on did not know of.
    pub(super) fn on(&self) -> bool {
        self.state.on
            && self
                .stops()
                .all(|save| self.state.seen_stops.contains(&save))
    }

    /// Every save of it, by its id.
    pub(super) fn saves(&self) -> impl Iterator<Item = Id> {
        self.saves.iter().map(|(id, _)| *id)
    }

    pub(super) fn stops(&self) -> impl Iterator<Item = Id> {
        self.saves
            .iter()
            .filter(|(_, save)| save.stopped)
            .map(|(id, _)| *id)
    }

    /// The saves under a label: none for a version saved before the definition had a document, and several where
    /// machines that did not know of each other each made one.
    pub(super) fn under(&self, version: u32) -> impl Iterator<Item = &VersionRow> {
        let start = self
            .saves
            .partition_point(|(_, save)| save.made.version < version);
        self.saves[start..]
            .iter()
            .map(|(_, save)| save)
            .take_while(move |save| save.made.version == version)
    }

    /// The saves under a label and every one before it.
    pub(super) fn up_to(&self, version: u32) -> impl Iterator<Item = &VersionRow> {
        let saves = self.saves.iter().map(|(_, save)| save);
        saves.take_while(move |save| save.made.version <= version)
    }

    /// What stands under a label: the cut of its save, or of its several saves together.
    pub(super) fn exact(&self, version: u32) -> Exact {
        let definition = self.state.definition;
        Exact {
            version: VersionRef {
                definition,
                version,
            },
            cut: together(self.under(version).map(|save| &save.cut)),
        }
    }
}

/// An exact version an agent is bound to, and the acts of the saves its binding was made on
/// ([`MadeRow::saves`]: none in a row from before the field).
pub(super) struct BoundTo {
    pub exact: Exact,
    saves: Vec<Id>,
}

impl BoundTo {
    /// Whether `save` is one the agent was made from: at the cut it is bound to, and not one made beside it at that
    /// very cut by a machine that changed nothing either.
    pub(super) fn is_of(&self, save: &VersionRow) -> bool {
        let cut = self.exact.cut.as_ref();
        cut.is_some_and(|cut| is_in(&save.cut, cut))
            && (self.saves.is_empty() || self.saves.contains(&save.act))
    }
}

/// One version by itself: what it says, before what it stands on is read with it.
#[derive(Clone)]
pub(super) struct Link {
    pub exact: Exact,
    pub sheet: Sheet,
    /// It was read as the newest of its definition, and not by its label or its cut.
    pub followed: bool,
}

impl<'a> Reads<'a> {
    /// Only definition rows may come from above the call. A pin to another pack's view stays local.
    pub(super) fn row(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key).filter(|row| {
            if row.kind.is_under(&crate::PACK) {
                is_at_or_enclosing(row.place, self.cx.place)
            } else {
                row.place.is_inside(&self.cx.place)
            }
        })
    }

    /// The rows of a table of the pack's own under a key prefix.
    fn scanned(&self, table: &Name, prefix: &[u8]) -> impl Iterator<Item = Row> + use<'a> {
        let place = self.cx.place;
        let rows = self
            .view
            .scan(table, prefix)
            .into_iter()
            .map(|(_, row)| row);
        rows.filter(move |row| is_at_or_enclosing(row.place, place))
    }

    fn made_rows(&self, prefix: &[u8]) -> impl Iterator<Item = (Place, MadeRow)> + use<'a> {
        self.scanned(&kinds::MADE, prefix)
            .filter_map(|row| Some((row.place, stored(&row).ok()?)))
    }

    /// A definition the call may read.
    pub(super) fn stands(&self, definition: &Id) -> Result<Stands, Refusal> {
        let row = self.row(&state_key(definition));
        self.stands_by(&row.ok_or_else(|| no_such_definition(definition))?)
    }

    /// Listing stays inside the call's place. A launch can also name a visible enclosing definition.
    pub(super) fn definitions(
        &self,
        include_enclosing: bool,
    ) -> impl Iterator<Item = Stands> + use<'a> {
        let reads = *self;
        self.scanned(&kinds::STATE, b"")
            .filter(move |row| include_enclosing || row.place.is_inside(&reads.cx.place))
            .filter_map(move |row| reads.stands_by(&row).ok())
    }

    /// The definition whose state row is `row`. A save that does not read is not left out: its label would be given
    /// again.
    fn stands_by(&self, row: &Row) -> Result<Stands, Refusal> {
        let state: StateRow = stored(row)?;
        let under = state.definition.to_stored();
        let saves = self.scanned(&kinds::VERSION, &under).map(|row| {
            let save: VersionRow = stored(&row)?;
            Ok((save.id()?, save))
        });
        let mut saves = saves.collect::<Result<Vec<(Id, VersionRow)>, Refusal>>()?;
        saves.sort_by_key(|(id, save)| (save.made.version, *id));
        Ok(Stands {
            place: row.place,
            revision: row.version(),
            state,
            saves,
        })
    }

    /// A definition for a write. A write is called at the definition's own place: from any other place, a wider one
    /// too, it is refused with the place to call at, so no write moves a row (the chief's rule 4).
    pub(super) fn to_write(&self, definition: &Id) -> Result<Stands, Refusal> {
        let stands = self.stands(definition)?;
        if stands.place != self.cx.place {
            let (id, place) = (definition.short(), stands.place);
            let why = format!("the definition {id} lives at {place:?}: call there");
            return Err(Refusal::new(words::NOT_AT_ITS_PLACE, why));
        }
        Ok(stands)
    }

    /// The newest version the view shows (an erase takes a version; its number is not given again).
    pub(super) fn newest_shown(&self, stands: &Stands) -> Option<VersionRef> {
        let definition = stands.state.definition;
        let document = self.row(&document_key(&definition)).is_some();
        let versions = (1..=stands.newest()).rev().map(|version| VersionRef {
            definition,
            version,
        });
        let mut shown = versions.filter(|made| {
            let of_the_document = stands.under(made.version).next().is_some();
            (document || !of_the_document) && self.row(&version_key(made)).is_some()
        });
        shown.next()
    }

    /// The document of a definition at `cut`, or as it stands: with every save of it, whichever machine made it.
    pub(super) fn document(
        &self,
        definition: &Id,
        cut: Option<&Cut>,
    ) -> Result<shared::Definition, Refusal> {
        let line = line_of(definition);
        if cut.is_some_and(|cut| cut.line != line) {
            return Err(no_such_definition(definition));
        }
        let reader = DefinitionReader {
            memory: self.memory,
            view: self.view,
        };
        let read = reader.read(&kinds::DOCUMENT, line, cut.map(|cut| &cut.at));
        read.map_err(|why| match why {
            DefinitionError::NotShown(_) => no_such_definition(definition),
            DefinitionError::Memory(refusal) => refusal,
            why => document::does_not_read(why),
        })
    }

    /// What a document says, with what the save it names beside it calls the models.
    fn sheet(&self, document: &shared::Definition) -> Result<Sheet, Refusal> {
        let mut sheet = document::sheet_of(document)?;
        if let Some(models) = &mut sheet.said.models
            && let Some(save) = models.labelled_by
        {
            let labels = read_entity(self.view, &labels_id(&save));
            let labels = labels.filter(|(row, _)| is_at_or_enclosing(row.place, self.cx.place));
            let fields = labels.map(|(_, labels)| labels.fields).unwrap_or_default();
            models.labels = labels_in(&fields, models.ids.len())?;
        }
        Ok(sheet)
    }

    /// One exact version, given only where the view gives its entity.
    pub(super) fn version(&self, exact: &Exact) -> Result<Link, Refusal> {
        let made = &exact.version;
        let row = self
            .row(&version_key(made))
            .ok_or_else(|| no_such_definition(&made.definition))?;
        let sheet = match &exact.cut {
            Some(cut) => self.sheet(&self.document(&made.definition, Some(cut))?)?,
            // The legacy reader expects to be at the version itself. Only this single version,
            // already checked against the call's place, is read there, never its neighbours.
            None => {
                let cx = ActContext {
                    place: row.place,
                    ..self.cx.clone()
                };
                let reads = Reads { cx: &cx, ..*self };
                Sheet::whole(&legacy::read(&reads, made)?)
            }
        };
        Ok(Link {
            exact: exact.clone(),
            sheet,
            followed: false,
        })
    }

    /// What the caller was made from, where that is `version`.
    pub(super) fn made_caller(&self, version: &VersionRef) -> Option<MadeRow> {
        let made = self.row(&made_key(&version.definition, &self.cx.actor.id))?;
        let made = stored::<MadeRow>(&made).ok();
        made.filter(|made| made.from == *version)
    }

    /// Whether the call is given the document of a definition as it stands. An agent that holds it by its binding alone
    /// is not: the Gate gives it the cuts it was made from and no other.
    pub(super) fn is_live(&self, definition: &Id) -> bool {
        self.document(definition, None).is_ok()
    }

    /// The exact version the caller is bound to under this label: of the definition it was made from, or, where its
    /// binding alone gives it the document, of one that definition stands on.
    pub(super) fn bound(&self, version: &VersionRef) -> Option<BoundTo> {
        if let Some(made) = self.made_caller(version) {
            let exact = made.versions().pop()?;
            let saves = made.saves;
            return Some(BoundTo { exact, saves });
        }
        if self.is_live(&version.definition) {
            return None;
        }
        let caller = self.cx.actor.id;
        let mut made = self.made_rows(b"").filter(|(_, made)| made.made == caller);
        made.find_map(|(_, made)| {
            let mut versions = made.versions().into_iter();
            let exact = versions.find(|exact| exact.version == *version && exact.cut.is_some())?;
            let saves = made.saves;
            Some(BoundTo { exact, saves })
        })
    }

    /// What a label stands for to this call: all that was saved under it, or for an agent that holds the definition by
    /// its binding alone the one cut it is bound to.
    pub(super) fn labelled(&self, version: &VersionRef) -> Result<Link, Refusal> {
        let exact = self.stands(&version.definition)?.exact(version.version);
        match self.version(&exact) {
            Err(refusal) if refusal.word == words::NO_SUCH_DEFINITION && exact.cut.is_some() => {
                self.version(&self.bound(version).ok_or(refusal)?.exact)
            }
            read => read,
        }
    }

    /// What a label stands for: the version saved under it, after every version it takes its words from. An agent is
    /// given the versions it was made from as they were then, whatever has been saved under their labels since.
    pub(super) fn under_label(&self, version: &VersionRef, fit: Fit) -> Result<Vec<Link>, Refusal> {
        if let Some(made) = self.made_caller(version) {
            return made
                .versions()
                .iter()
                .map(|exact| self.version(exact))
                .collect();
        }
        self.chain(self.labelled(version)?, fit)
    }

    /// A definition as it stands, under its newest label. Two saves that did not know of each other are both in it.
    pub(super) fn latest(&self, stands: &Stands) -> Result<Link, Refusal> {
        self.latest_shown(stands)?
            .ok_or_else(|| no_such_definition(&stands.state.definition))
    }

    pub(super) fn latest_shown(&self, stands: &Stands) -> Result<Option<Link>, Refusal> {
        self.newest_shown(stands)
            .map(|version| self.current(stands, &version))
            .transpose()
    }

    fn current(&self, stands: &Stands, version: &VersionRef) -> Result<Link, Refusal> {
        let mut exact = stands.exact(version.version);
        // Where a later save is not shown to this call, the document as it stands says that save's words too: what is
        // shown is then what stands under this label. An agent that holds the document by its binding alone is given
        // what it was made from: the Gate gives it its own cuts, and a save made beside its own is not in them.
        let live = if exact.cut.is_none() {
            None
        } else if stands.newest() != version.version {
            let link = self.labelled(version)?;
            return Ok(Link {
                followed: true,
                ..link
            });
        } else {
            match self.document(&version.definition, None) {
                Ok(document) => Some(document),
                Err(refusal) if refusal.word == words::NO_SUCH_DEFINITION => {
                    exact = self.bound(version).ok_or(refusal)?.exact;
                    None
                }
                Err(refusal) => return Err(refusal),
            }
        };
        let Some(document) = live else {
            let link = self.version(&exact)?;
            return Ok(Link {
                followed: true,
                ..link
            });
        };
        let sheet = self.sheet(&document)?;
        exact.cut = Some(document.cut);
        Ok(Link {
            exact,
            sheet,
            followed: true,
        })
    }

    /// The definition as it stands, after every version it takes its words from. To an agent that holds it by its
    /// binding alone that is the cut it is bound to, with each version before it at the cut it is bound to as well.
    fn standing(&self, stands: &Stands) -> Result<Vec<Link>, Refusal> {
        let leaf = self.latest(stands)?;
        let version = leaf.exact.version;
        let bound = self.made_caller(&version).map(|made| made.versions());
        let bound = bound.filter(|bound| {
            leaf.exact.cut.is_some()
                && bound.last() == Some(&leaf.exact)
                && !self.is_live(&version.definition)
        });
        match bound {
            Some(bound) => bound.iter().map(|exact| self.version(exact)).collect(),
            None => self.chain(leaf, Fit::Rest),
        }
    }

    /// Who saved what was read of a label, and when: of several saves the last. To an agent that is given the cut it is
    /// bound to, of the definition it was made from or of one that stands on, the save it was bound on; where no row of
    /// that save is here, the read is refused, and nothing is told of a save made beside it.
    fn saved(&self, stands: &Stands, read: &Link) -> Result<(Id, Moment), Refusal> {
        let made = &read.exact.version;
        let when = |save: &&VersionRow| (save.saved_at, save.act);
        // Who reads the definition as it stands is told of all that was saved, bound to it or not.
        let as_it_stands = read.followed && self.is_live(&made.definition);
        let bound = (!as_it_stands).then(|| self.bound(made)).flatten();
        let bound = bound.filter(|bound| bound.exact == read.exact && bound.exact.cut.is_some());
        if let Some(bound) = bound {
            let saves = stands.under(made.version);
            let own = saves.filter(|save| bound.is_of(save)).max_by_key(when);
            let own = own.ok_or_else(|| no_such_definition(&made.definition))?;
            return Ok((own.saved_by, own.saved_at));
        }
        if let Some(save) = stands.under(made.version).max_by_key(when) {
            return Ok((save.saved_by, save.saved_at));
        }
        let form = legacy::form(self, made)?;
        Ok((form.saved_by, form.saved_at))
    }

    /// True for the definition a launch names by `name`: its name to the letter, or its selector.
    pub(super) fn is_called(&self, stands: &Stands, name: &str) -> bool {
        selector(&stands.state.definition) == name
            || self
                .newest_shown(stands)
                .and_then(|newest| self.name(stands, &newest))
                .as_deref()
                == Some(name)
    }

    /// The name of a definition: of its newest version, where one machine alone made each. Else the name as the saves
    /// together give it, for the label of the version's entity is that of one of them.
    fn name(&self, stands: &Stands, newest: &VersionRef) -> Option<String> {
        let (_, entity) = read_entity(self.view, &version_id(newest))?;
        let one_each = stands
            .saves
            .windows(2)
            .all(|pair| pair[0].1.made.version != pair[1].1.made.version);
        if one_each {
            return Some(entity.label);
        }
        let chain = self
            .chain(self.current(stands, newest).ok()?, Fit::Rest)
            .ok()?;
        let content = content_of(&chain, Fit::Rest).ok()?;
        Some(content.fields.name)
    }
}

impl AgentDefinitionsBody {
    pub(super) fn get(&self, reads: Reads<'_>, args: GetArgs) -> Result<Answer, Refusal> {
        let definition = args.definition;
        let stands = reads.stands(&definition)?;
        let labelled = args.version.map(|version| VersionRef {
            definition,
            version,
        });
        let chain = match labelled {
            Some(version) => reads.under_label(&version, Fit::Rest)?,
            None => reads.standing(&stands)?,
        };
        let leaf = chain
            .last()
            .ok_or_else(|| no_such_definition(&definition))?;
        let made = leaf.exact.version;
        let (saved_by, saved_at) = reads.saved(&stands, leaf)?;
        // The seat as saved (none when the version names none), so a get, edit, save round trip pins no default; the
        // seat resolved with `agentdef.default_seat` is `agentdef.seat_of`'s answer alone.
        let fields = content_of(&chain, Fit::Rest)?.answered();
        let seen = DefinitionSeen {
            made,
            version_id: version_id(&made).0,
            newest: stands.newest(),
            on: stands.on(),
            retired: stands.state.retired,
            forked_from: stands.state.forked_from,
            place: stands.place,
            saved_at,
            saved_by,
            fields,
        };
        Ok(answering(&seen, Batch::new()))
    }

    pub(super) fn list(&self, reads: Reads<'_>, input: ListInput) -> Result<Answer, Refusal> {
        let ListInput { args, usable } = input;
        let words = args.words.as_deref().map(str::to_lowercase);
        let mut listed = Vec::new();
        for stands in reads.definitions(false) {
            let retired = stands.state.retired;
            if (retired && !args.with_retired) || (usable && !reads.usable(&stands)) {
                continue;
            }
            // The newest version the reader is shown; a definition whose every version is erased is not listed.
            let Some(newest) = reads.newest_shown(&stands) else {
                continue;
            };
            let Some(name) = reads.name(&stands, &newest) else {
                continue;
            };
            let said = |words: &String| usable || name.to_lowercase().contains(words.as_str());
            if words.as_ref().is_none_or(said) {
                listed.push(DefinitionListed {
                    newest,
                    name,
                    on: stands.on(),
                    retired,
                });
            }
        }
        if usable {
            listed = to_choose_from(listed, args.words.as_deref());
        }
        Ok(answering(&listed, Batch::new()))
    }

    pub(super) fn made_from(
        &self,
        reads: Reads<'_>,
        args: MadeFromArgs,
    ) -> Result<Answer, Refusal> {
        reads.stands(&args.definition)?;
        let made: Vec<MadeSeen> = reads.made(&args.definition).collect();
        Ok(answering(&made, Batch::new()))
    }

    /// The definition, version, state and seat of the first visible binding, preferring a local one.
    pub(super) fn seat_of(&self, reads: Reads<'_>, args: SeatOfArgs) -> Result<Answer, Refusal> {
        let made = reads.made_row(&args.agent)?;
        let stands = reads.stands(&made.from.definition)?;
        let seat = reads.made_of(&made)?.fields.seat;
        let out = SeatOf {
            definition: made.from.definition,
            version: made.from.version,
            on: stands.on(),
            retired: stands.state.retired,
            seat: seat.unwrap_or_else(|| default_seat(reads.cx)),
        };
        Ok(answering(&out, Batch::new()))
    }
}

impl Reads<'_> {
    /// The residents and runs made from a definition, as the call may see them.
    pub(super) fn made(&self, definition: &Id) -> impl Iterator<Item = MadeSeen> {
        self.made_rows(&definition.to_stored())
            .map(|(_, made)| made.seen())
    }

    /// The keys begin with the definition, not the agent. Keep the first enclosing match
    /// only if the rest of the scan finds none inside the call's place.
    fn made_row(&self, agent: &Id) -> Result<MadeRow, Refusal> {
        let mut enclosing = None;
        for (place, made) in self.made_rows(b"") {
            if made.made != *agent {
                continue;
            }
            if place.is_inside(&self.cx.place) {
                return Ok(made);
            }
            enclosing.get_or_insert(made);
        }
        enclosing.ok_or_else(|| {
            let agent = agent.short();
            let why = format!("no definition at the call's place names {agent} as made from it");
            Refusal::new(words::NO_SUCH_AGENT, why)
        })
    }

    /// The version the caller itself is made from: what a change that names no base changes.
    pub(super) fn own_version(&self) -> Result<Exact, Refusal> {
        let made = self.made_row(&self.cx.actor.id)?;
        let last = made.versions().pop();
        last.ok_or_else(|| no_such_definition(&made.from.definition))
    }
}

/// `listed` as a launch chooses among them: those of the name or with the selector `named`, all of them where it is
/// `None`. One whose name another has too is listed by its selector.
fn to_choose_from(listed: Vec<DefinitionListed>, named: Option<&str>) -> Vec<DefinitionListed> {
    let mut of_a_name: BTreeMap<String, usize> = BTreeMap::new();
    for one in &listed {
        *of_a_name.entry(one.name.clone()).or_default() += 1;
    }
    let chosen = |one: &DefinitionListed| {
        let selector = selector(&one.newest.definition);
        named.is_none_or(|named| named == one.name || named == selector)
    };
    let shown = |mut one: DefinitionListed| {
        if of_a_name[&one.name] > 1 {
            one.name = selector(&one.newest.definition);
        }
        one
    };
    listed.into_iter().filter(chosen).map(shown).collect()
}

/// The seat of a definition that names none: the default seat in force at the call.
pub(super) fn default_seat(cx: &ActContext) -> Name {
    match cx.settings.get(&keys::DEFAULT_SEAT) {
        Some(Value::Name(seat)) => seat.clone(),
        _ => DEFAULT_SEAT,
    }
}
