//! A listener can keep a copy only while its own view shows the source.

use super::{Act, Example, answer};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, BodyForm, Callers, Declaration, EffectDecl, HeardChanges, Undo, VerbDecl, Version};

pub const PACK: Name = Name::new("shelfwatch");

pub const HEARD_SHELF: Name = Name::new("library.shelf");

pub const HEARD_CARD: Name = Name::new("library.card");

pub const HEARD: Name = Name::new("shelfwatch.heard");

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
    d.verbs = vec![VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(HEARD, FORM_HEARD, FORM_COUNT, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS])
    }];
    // The Grant the pack asks for itself: the power its job runs under, and the read that reaches a row's place.
    d.grant_asked.powers = [powers::WORK, powers::READ].into_iter().collect();
    d
}

pub(super) fn body() -> Example {
    Example(declaration(), call)
}

pub fn seen_key(row: &RowKey) -> RowKey {
    RowKey::new(KIND_SEEN, row.key.clone())
}

fn call(Act { view, input, .. }: Act<'_>) -> Result<Answer, Refusal> {
    let heard = HeardChanges::read(input)?;
    let mut batch = Batch::new();
    for change in &heard.changes {
        let seen = seen_key(&change.key);
        match view.get(&change.key) {
            // The row as it stands, read through this act's own view: another pack's row, given by its reader rule.
            Some(row) => {
                batch = batch.put(Draft::of(seen, KIND_SEEN, row.place, &(change.kind.clone(), row.body.len() as u64)))
            }
            // Gone: the row kept for it goes, read first (this entry runs at the vault's level).
            None if view.get(&seen).is_some() => batch = batch.delete(seen),
            None => {}
        }
    }

    Ok(answer(&(heard.changes.len() as u64), batch))
}
