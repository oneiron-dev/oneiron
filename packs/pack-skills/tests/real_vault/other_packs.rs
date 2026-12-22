//! What other packs lean on, each proved with a stand-in pack that spells this pack's names and forms AGAIN, as a
//! builder who reads only the published names would: a pack that ships a skill file, and a filler of `skills.rank`.

use core_pack_api::base::register::{Name};
use core_pack_api::decls::checkin::classes;
use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use pack_skills::{verbs};

// ---- A pack that ships a skill file -----------------------------------------------------------------------------

// ---- A pack whose verbs call skills inside the person's act ------------------------------------------------------

const RELAY: Name = Name::new("relay");
const RELAY_SAVE: Name = Name::new("relay.save");
const RELAY_ADMIT: Name = Name::new("relay.admit");
const RELAY_ROWS: Name = Name::new("relay.rows");
const RELAY_FORM: Name = Name::new("relay.form.any");

/// A pack whose verbs hand their own input on to `skills.save` and `skills.admit` in one nested call each.
fn relay() -> Declaration {
    let mut d = Declaration::new(RELAY, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: RELAY_ROWS, guarded: false }];
    let write = |name: Name| VerbDecl::write(name, RELAY_FORM, RELAY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[RELAY_ROWS]);
    d.verbs = vec![write(RELAY_SAVE), write(RELAY_ADMIT)];
    d.grant_asked.powers = [verbs::SAVE, verbs::ADMIT, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d
}

// ---- A filler of `skills.rank` ----------------------------------------------------------------------------------

const RANKER: Name = Name::new("ranker");
const RANKER_ENTRY: Name = Name::new("ranker.score");
const RANKER_FORM: Name = Name::new("ranker.form.any");

fn ranker() -> Declaration {
    let mut d = Declaration::new(RANKER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![Name::new("skills.rank")];
    d.verbs = vec![VerbDecl::read(RANKER_ENTRY, RANKER_FORM, RANKER_FORM).filling(Name::new("skills.rank"), Name::new("skills.rank.score"))];
    d.grant_asked.powers = [RANKER_ENTRY].into_iter().collect();
    d
}


// ---- A pack that hears a load ----------------------------------------------------------------------------------
