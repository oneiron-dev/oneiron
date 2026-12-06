//! The example of a pack that HEARS ANOTHER PACK'S PLAIN TABLE (the packs' need C-2): `shelfwatch` hears two kinds
//! of the `library` pack and keeps one row for each row it was told of.
//!
//! What it shows: a kind of a plain table whose rows are read by "anyone in the place"
//! (`ReaderRule::AnyoneInThePlace`) is told to a pack that lists it in `hears`, where that pack's own Grant reaches
//! the row's place, and the entry reads the row through the view of its own act, as it reads a row of Memory's. A
//! kind read by the readers of its sources (the library's cards) is told where the pack's own act may read the row
//! by that rule: its place and every source of it (need CHID-N4). The names are the publisher's, spelt here a second time.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};

pub const PACK: Name = Name::new("shelfwatch");

/// The library's plain table read by anyone in the place.
pub const HEARD_SHELF: Name = Name::new("library.shelf");
/// The library's plain table read by the readers of its sources: told where the pack may read the card's page.
pub const HEARD_CARD: Name = Name::new("library.card");

/// The entry that hears: the job, and the verb of the same name that only the core calls.
pub const HEARD: Name = Name::new("shelfwatch.heard");

/// One row per row it was told of and could read, under that row's own key and at its place: the row's kind, and
/// how many bytes the row held when it was read. No word of the row.
pub const KIND_SEEN: Name = Name::new("shelfwatch.seen");

const EFFECT_ROWS: Name = Name::new("shelfwatch.rows");
const FORM_HEARD: Name = Name::new("shelfwatch.form.heard");
const FORM_COUNT: Name = Name::new("shelfwatch.form.count");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_SEEN, KIND_SEEN, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.hears = vec![HEARD_SHELF, HEARD_CARD];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(powers::WORK)];
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM_HEARD, FORM_COUNT, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) }];
    // The Grant the pack asks for itself: the power its job runs under, and the read that reaches a row's place.
    d.grant_asked.powers = [powers::WORK, powers::READ].into_iter().collect();
    d
}

pub fn body() -> ShelfWatchBody {
    ShelfWatchBody(declaration())
}

pub struct ShelfWatchBody(Declaration);

/// The row kept for a heard row: the same key in this pack's own table.
pub fn seen_key(row: &RowKey) -> RowKey {
    RowKey::new(KIND_SEEN, row.key.clone())
}

impl CompiledBody for ShelfWatchBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        for change in &heard.changes {
            let seen = seen_key(&change.key);
            match view.get(&change.key) {
                // The row as it stands, read through this act's own view: another pack's row, given by its reader rule.
                Some(row) => batch = batch.put(Draft::of(seen, KIND_SEEN, row.place, &(change.kind.clone(), row.body.len() as u64))),
                // Gone: the row kept for it goes, read first (this entry runs at the vault's level).
                None if view.get(&seen).is_some() => batch = batch.delete(seen),
                None => {}
            }
        }
        Ok(Answer { output: postcard::to_allocvec(&(heard.changes.len() as u64)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
