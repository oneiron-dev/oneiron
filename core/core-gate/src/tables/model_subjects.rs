//! The one registry of what a model can cite: from a row's declared kind and its key to the prefix
//! of its alias and its own long id.
//!
//! A table is a storage envelope: Memory's entity table holds a note, a task, a person and a
//! project alike, and a turn's key begins with the id of its conversation. So the answer goes by
//! the declared kind and by the key its owner writes, and names the note, the turn or the claim
//! itself. It reads no row and nothing a session saw, so an old row and a put that is not committed
//! yet get the same answer.
//!
//! An alias stands beside the full id: a row with no answer here is still named by its full id.

use crate::Gate;
use core_base::Id;
use core_base::register::Name;
use core_memory::KIND_CONTACT;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_people::person::KIND_PERSON;
use core_project::revision::home_room_of;
use core_project::{KIND_PROJECT, ProjectId};
use core_rows::conversation::{TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN};
use core_rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_rows::scope::{Axis, Place};
use core_rows::store::RowKey;
use core_run::{KIND_WORK, TABLE_WORK};
use core_scope::{KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD};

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

/// The kinds known by name, each kept in one layout and no other: those with a prefix of their own,
/// and Memory's own in its shared tables. A pack's kind is spelled out: the Gate leans on no pack.
const RESERVED: &[(Name, Layout)] = &[
    (Name::new("notes.note"), layout(TABLE_ENTITY, 1, "no")),
    (
        Name::new("notes.private_note"),
        layout(TABLE_ENTITY, 1, "no"),
    ),
    (KIND_PERSON, layout(TABLE_ENTITY, 1, "pr")),
    (Name::new("tasks.task"), layout(TABLE_ENTITY, 1, "tk")),
    (KIND_PROJECT, layout(TABLE_ENTITY, 1, "pj")),
    (KIND_ROOM_ROSTER, layout(TABLE_ROOM, 1, "rm")),
    (KIND_THREAD_AUDIENCE, layout(TABLE_THREAD, 1, "th")),
    (TABLE_CONVERSATION, layout(TABLE_CONVERSATION, 1, "cv")),
    (TABLE_SESSION, layout(TABLE_SESSION, 2, "ss")),
    (TABLE_TURN, layout(TABLE_TURN, 2, "tn")),
    (TABLE_MESSAGE, layout(TABLE_MESSAGE, 3, "ms")),
    (Name::new("codemode.run"), layout(TABLE_RECORD, 1, "rn")),
    (KIND_WORK, layout(TABLE_WORK, 1, "wk")),
    // Memory's own, cited as ordinary things. They are known here, so in another shared table they
    // name nothing; a kind not known here is an ordinary thing of the shared table it is in.
    (KIND_CLAIM, layout(TABLE_CLAIM, 2, "cl")),
    (KIND_RECORD, layout(TABLE_RECORD, 1, "rc")),
    (KIND_CONTACT, layout(TABLE_ENTITY, 1, "en")),
];

/// Kinds that sit in Memory's shared tables and are no object of their own to cite.
const NOT_CITED: &[Name] = &[
    // A channel's transport handle: it holds no words and no field, only its binding hangs on it.
    Name::new("channels.thread"),
    // Book-keeping: a run was shown a version of a skill. The skill itself is cited.
    Name::new("skills.load"),
    // Book-keeping: the mark on an act whose model its person is not admitted on.
    Name::new("persona.unadmitted"),
    // What a persona's claims hang on, made from the id of a person who is cited as a person.
    Name::new("persona.subject"),
];

/// Memory's shared tables, where any pack keeps ordinary things under kinds of its own.
const ORDINARY: &[Layout] = &[
    layout(TABLE_ENTITY, 1, "en"),
    layout(TABLE_RECORD, 1, "rc"),
    layout(TABLE_CLAIM, 2, "cl"),
];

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
    /// `None` for a row that is no object to cite (book-keeping, a grant, an authority log, a
    /// revision, custody, a transport's handle), and for a key the kind's owner does not write.
    pub fn model_subject(kind: &Name, key: &RowKey) -> Option<(&'static str, Id)> {
        let layout = match RESERVED.iter().find(|(reserved, _)| reserved == kind) {
            Some((_, layout)) => layout,
            None if NOT_CITED.contains(kind) => return None,
            None => ORDINARY.iter().find(|shared| shared.table == key.table)?,
        };
        if layout.table != key.table {
            return None;
        }
        Some((layout.prefix, own_id(&key.key, layout.ids)?))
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
    pub fn model_subjects(kind: &Name, key: &RowKey, place: Place) -> Vec<(&'static str, Id)> {
        let on = |prefix, axis| match axis {
            Axis::One(id) => Some((prefix, id)),
            Axis::Whole => None,
        };
        let home_room = |project: Option<(&'static str, Id)>| {
            project.map(|(_, id)| ("rm", home_room_of(ProjectId(id))))
        };
        let own = Self::model_subject(kind, key);
        let project = on("pj", place.project);
        let in_order_of_what_is_known = [
            own,
            home_room(own.filter(|(prefix, _)| *prefix == "pj")),
            Some(("wd", place.world)),
            on("fc", place.facet),
            project,
            home_room(project).filter(|(_, room)| place.relationship == Axis::One(*room)),
        ];
        let mut named: Vec<(&'static str, Id)> = Vec::new();
        for subject in in_order_of_what_is_known.into_iter().flatten() {
            if named.iter().all(|(_, id)| *id != subject.1) {
                named.push(subject);
            }
        }
        named
    }
}
