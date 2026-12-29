//! The declaration of the seat: data only. No kind, no Setting, no job, no hook, no table of outside requests
//! (`CHOICE[endpoint-through-model-routing]`, the brief part 9): every effect of this seat is one call into
//! `model-routing`, which passes the Gate on its own.

use crate::forms::names as form;
use crate::{PACK, outside, verbs, words};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 4, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: crate::effects::REQUEST_HANDED, guarded: false }];
    d.verbs = vec![
        VerbDecl::read(verbs::DESCRIBE, form::NOTHING, form::ENDPOINTS_SEEN),
        // NAMES[agent-dispatch]: the describe entry is a READ.
        VerbDecl::read(verbs::SEAT_DESCRIBE, form::SEAT_NOTHING, form::SEAT_DESCRIBED).filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_DESCRIBE),
        run_entry(),
        // A note between two tries: this seat keeps no run between tries, so it takes none. Nothing is written.
        VerbDecl::read(verbs::SEAT_NOTE, form::SEAT_NOTE, form::SEAT_NOTED).filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_NOTE),
    ];
    d.ports_filled = vec![outside::DISPATCH_SEAT];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: vec![words::ANSWERED, words::ANSWERED_WITHOUT_PERSON, words::REFUSED_BY_ENDPOINT, words::END_NOT_KNOWN],
        error_words: vec![words::UNREADABLE, words::NOT_THIS_SEAT, words::AGENT_OFF, words::NO_ENDPOINT_NAMED, words::SLUG_NOT_BOUND, words::ANSWER_NOT_AT_HAND, words::CALL_HELD_FOR_AN_ASK],
        role_presets: Vec::new(),
    };
    // The entries run inside `agent-dispatch`'s try; what they call is called under these powers. The brief names
    // `model.generate`: the lead's ruling sends a try to ONE offer, so the attempt verbs stand in its place.
    // The core's read power is for the kit alone: `persona.kit.compile` runs inside the try and is shown a row only
    // where every holder on the way may read (a verb held by name shows none). The seat's own body reads no row.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::SEAT_DESCRIBE,
            verbs::SEAT_RUN,
            verbs::SEAT_NOTE,
            outside::AGENTDEF_GET,
            outside::AGENTDEF_SEAT_OF,
            outside::MODEL_OFFERS,
            outside::MODEL_ATTEMPT_FREE_UNKEPT,
            outside::MODEL_ATTEMPT_PAID_UNKEPT,
            outside::PERSONA_KIT_COMPILE,
            outside::PERSONA_POWER_KIT_COMPILE,
            READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The entry of `dispatch.seat.run`, a write of reversible work done once per try. It reaches one effect: the request
/// it hands to `model-routing`, whose attempt (`Undo::OneWay`) reaches that pack's own. Its answer carries the
/// endpoint's words (the exhaust), so the Gate keeps none of it past an erase.
/// The undo is the port's, not the guide's "a send is one-way": agent-dispatch's names fix the entry as reversible
/// work and say it "must not be declared so that its own call is held (not a send, not one-way)": a one-way entry
/// is held for an ask and the dispatcher fails the run `dispatch.seat_waits_for_an_ask` (NAMES[agent-dispatch]).
fn run_entry() -> VerbDecl {
    let mut entry = VerbDecl::write(verbs::SEAT_RUN, form::SEAT_RUN, form::SEAT_ENDED, REVERSIBLE_WORK, Undo::Unstated, &[crate::effects::REQUEST_HANDED]).filling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    entry.answer_not_kept = true;
    entry
}
