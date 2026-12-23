//! The pack's declaration: what the Owner installs. It asks no Grant for itself and gives no role a power, so
//! nothing here acts or is open to anyone until the Owner says who may.

use crate::filing::kinds;
use crate::forms::names;
use crate::requirements::key;
use crate::{PACK, effects, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, Undo, VerbDecl, Version};

pub const VERSION: Version = Version::new(0, 2, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = kinds();
    d.keys = vec![key()];
    d.effects = vec![EffectDecl {
        name: effects::ROWS,
        guarded: false,
    }];
    d.verbs = vec![
        VerbDecl::write(
            verbs::FILE,
            names::FILING,
            names::PAIR,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        ),
        VerbDecl::read(verbs::READ, names::LOOKUP, names::INSPECTION),
        // Work inside the vault, not a send, and it says itself that it has no way back: a person whom no role or
        // mode row lets go is asked first (Check-in's `is_ordinary_reversible_work`).
        VerbDecl::write(
            verbs::PUBLISH,
            names::PAIR,
            names::PAIR,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[effects::ROWS],
        ),
    ];
    d.words.purposes = vec![Name::new("release.record_origin")];
    d.words.receipt_words = vec![words::READY];
    d.words.error_words = words::ERRORS.to_vec();
    d
}
