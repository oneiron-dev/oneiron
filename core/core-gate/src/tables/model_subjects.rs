//! The one registry of what a model can cite: from a row's declared kind and its key to the prefix
//! of its alias and its own long id.
//!
//! A table is a storage envelope: Memory's entity table holds a note, a task, a person and a
//! project alike, and a turn's key begins with the id of its conversation. So the answer goes by
//! the declared kind and by the key its owner writes, and names the note, the turn or the claim
//! itself. It reads no row and nothing a session saw, so an old row and a put that is not committed
//! yet get the same answer.
//!
//! The core's own kinds are listed here. What a pack's kind is cited by, the pack says itself
//! (`Declaration::cited`): [`cited`] reads it once, when the tables are put together.
//!
//! An alias stands beside the full id: a row with no answer here is still named by its full id.

use crate::Gate;
use crate::kinds::model_numbers;
use core_base::Id;
use core_base::register::Name;
use core_memory::KIND_CONTACT;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack::Tables;
use core_pack_api::{Citation, Declaration, Version};
use core_people::person::KIND_PERSON;
use core_project::revision::home_room_of;
use core_project::{KIND_PROJECT, ProjectId};
use core_rows::conversation::{TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN};
use core_rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{KindDecl, RowKey, View};
use core_run::{KIND_WORK, TABLE_WORK};
use core_scope::{KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// How the rows of one sort of object are kept, and the prefix a model cites them by.
struct Layout {
    table: Name,
    /// How many whole stored ids a key is made of. The last is the object's own; the ones before
    /// it are what it hangs on (a turn's conversation, a claim's subject).
    ids: usize,
    prefix: &'static str,
}

const fn layout(table: Name, ids: usize, prefix: &'static str) -> Layout {
    Layout { table, ids, prefix }
}

/// The core's own kinds, each kept in one layout and no other: those with a prefix of their own,
/// and Memory's own in its shared tables.
const RESERVED: &[(Name, Layout)] = &[
    (KIND_PERSON, layout(TABLE_ENTITY, 1, "pr")),
    (KIND_PROJECT, layout(TABLE_ENTITY, 1, "pj")),
    (KIND_ROOM_ROSTER, layout(TABLE_ROOM, 1, "rm")),
    (KIND_THREAD_AUDIENCE, layout(TABLE_THREAD, 1, "th")),
    (TABLE_CONVERSATION, layout(TABLE_CONVERSATION, 1, "cv")),
    (TABLE_SESSION, layout(TABLE_SESSION, 2, "ss")),
    (TABLE_TURN, layout(TABLE_TURN, 2, "tn")),
    (TABLE_MESSAGE, layout(TABLE_MESSAGE, 3, "ms")),
    (KIND_WORK, layout(TABLE_WORK, 1, "wk")),
    // Memory's own, cited as ordinary things. They are known here, so in another shared table they
    // name nothing; a kind nobody says a word of is an ordinary thing of the shared table it is in.
    (KIND_CLAIM, layout(TABLE_CLAIM, 2, "cl")),
    (KIND_RECORD, layout(TABLE_RECORD, 1, "rc")),
    (KIND_CONTACT, layout(TABLE_ENTITY, 1, "en")),
];

/// The prefixes of what a place holds: its world and its facet.
const WORLD: &str = "wd";
const FACET: &str = "fc";

/// Memory's shared tables, where any pack keeps ordinary things under kinds of its own.
const ORDINARY: &[Layout] = &[
    layout(TABLE_ENTITY, 1, "en"),
    layout(TABLE_RECORD, 1, "rc"),
    layout(TABLE_CLAIM, 2, "cl"),
];

/// What a declaration that the catalogue holds says of its kinds: its pack, its version and its citations.
pub(super) type Held = (Name, Version, Vec<(Name, Citation)>);

/// How the packs' kinds are cited (`Tables::cited`). A kind that a declaration of `in_use` declares is cited as that
/// one says: a compiled pack's is the program's own, so its word counts on a vault whose Owner accepted an older one.
/// Any other kind was left by a declaration of `held`, and is cited as the newest of them says that says anything.
///
/// Letters are the core's own first, then the pack's that came into force first ([`stands_since`]), for each of its
/// kinds that asks for them. A kind that asks for letters it cannot have is left out, so its rows are ordinary things
/// of their table; nothing is refused.
pub(super) fn cited<'a>(
    in_use: impl Iterator<Item = &'a Declaration>,
    mut held: Vec<Held>,
    catalogue: &dyn View,
) -> BTreeMap<Name, Citation> {
    let mut said: BTreeMap<Name, (Name, Option<Citation>)> = BTreeMap::new();
    for decl in in_use {
        for kind in &decl.kinds {
            let citation = decl.cited.iter().find(|(of, _)| *of == kind.name);
            let citation = citation.map(|(_, citation)| citation.clone());
            said.insert(kind.name.clone(), (decl.name.clone(), citation));
        }
    }
    held.sort_by_key(|(_, version, _)| Reverse(*version));
    for (pack, _, cited) in held {
        for (kind, citation) in cited {
            said.entry(kind)
                .or_insert_with(|| (pack.clone(), Some(citation)));
        }
    }
    let mut whose: BTreeMap<String, Name> = BTreeMap::new();
    for (pack, citation) in said.values() {
        let Some(Citation::As(letters)) = citation else {
            continue;
        };
        let first = whose.entry(letters.clone()).or_insert_with(|| pack.clone());
        if first != pack && stands_since(catalogue, pack) < stands_since(catalogue, first) {
            *first = pack.clone();
        }
    }
    said.into_iter()
        .filter_map(|(kind, (pack, citation))| match citation? {
            Citation::As(letters) if !is_free(&letters) || whose.get(&letters) != Some(&pack) => {
                None
            }
            citation => Some((kind, citation)),
        })
        .collect()
}

/// True for letters a pack's kind may have: a thing's number can have them, and no kind and no part of a place of the
/// core's own does.
fn is_free(letters: &str) -> bool {
    let of_kinds = RESERVED.iter().map(|(_, layout)| layout.prefix);
    model_numbers::name_a_thing(letters)
        && !of_kinds.chain([WORLD, FACET]).any(|own| own == letters)
}

/// Where `pack` stands among those that ask for the same letters: the one that came into force first
/// (`core_pack::catalogue::first_in_force`) before the rest, one that never was in force after them all, and two that
/// stand level by their name. The same answer wherever the same rows are.
fn stands_since<'n>(
    catalogue: &dyn View,
    pack: &'n Name,
) -> (bool, Option<(Moment, Id)>, &'n Name) {
    match core_pack::catalogue::read_row(catalogue, pack) {
        Ok(Some((_, row))) if !row.was_in_force().is_empty() => {
            let since = core_pack::catalogue::first_in_force(catalogue, &row);
            (false, since, pack)
        }
        _ => (true, None, pack),
    }
}

/// The last of the `ids` whole stored ids that `key` is; `None` for a key of any other layout.
fn own_id(key: &[u8], ids: usize) -> Option<Id> {
    if key.len() != 33 * ids {
        return None;
    }
    key.chunks(33)
        .map(Id::from_stored)
        .reduce(|before, own| before.and(own))
        .flatten()
}

impl Gate {
    /// What the row of `kind` at `key` is to a model: the prefix of its alias and its own long id.
    ///
    /// A pack's kind has the letters its pack asks for (`Tables::cited`), in the one table its
    /// declaration in force keeps it in, with the layout Memory gives that table.
    ///
    /// `None` for a row that is no object to cite (book-keeping, a grant, an authority log, a
    /// revision, custody, a transport's handle), and for a key the kind's owner does not write.
    pub fn model_subject<'t>(
        tables: &'t Tables,
        kind: &Name,
        key: &RowKey,
    ) -> Option<(&'t str, Id)> {
        if let Some((_, own)) = RESERVED.iter().find(|(reserved, _)| reserved == kind) {
            if own.table != key.table {
                return None;
            }
            return Some((own.prefix, own_id(&key.key, own.ids)?));
        }
        let shared = ORDINARY.iter().find(|shared| shared.table == key.table)?;
        let is_its_table = |kept: &KindDecl| kept.table == key.table;
        let prefix = match tables.cited.get(kind) {
            None => shared.prefix,
            Some(Citation::As(own)) if tables.kinds.get(kind).is_none_or(is_its_table) => own,
            Some(_) => return None,
        };
        Some((prefix, own_id(&key.key, shared.ids)?))
    }

    /// The row of `kind` at `key` ([`Gate::model_subject`]) and the parts of its place that this
    /// call knows, each long id under one prefix only.
    ///
    /// The row's own answer comes first, and for a project the home room its id gives. Then the
    /// world, and the facet and the project the place holds; an axis that is `Whole` gives nothing.
    /// The relationship axis may hold a relationship's id or a room's, and the place does not say
    /// which. Its id is named when it is the home room of the place's project, or is named already
    /// as something else here. Any other is left out, and is no `rl` by a guess: the room's own row
    /// says `rm`, and an id has one prefix whichever row is read first. The place as a whole is no
    /// id; it is the ledger's to name.
    pub fn model_subjects<'t>(
        tables: &'t Tables,
        kind: &Name,
        key: &RowKey,
        place: Place,
    ) -> Vec<(&'t str, Id)> {
        let on = |prefix, axis| match axis {
            Axis::One(id) => Some((prefix, id)),
            Axis::Whole => None,
        };
        let home_room = |project: Option<(&'t str, Id)>| {
            project.map(|(_, id)| ("rm", home_room_of(ProjectId(id))))
        };
        let own = Self::model_subject(tables, kind, key);
        let project = on("pj", place.project);
        let in_order_of_what_is_known = [
            own,
            home_room(own.filter(|(prefix, _)| *prefix == "pj")),
            Some((WORLD, place.world)),
            on(FACET, place.facet),
            project,
            home_room(project).filter(|(_, room)| place.relationship == Axis::One(*room)),
        ];
        let mut named: Vec<(&'t str, Id)> = Vec::new();
        for subject in in_order_of_what_is_known.into_iter().flatten() {
            if named.iter().all(|(_, id)| *id != subject.1) {
                named.push(subject);
            }
        }
        named
    }
}
