//! The declaration of the vault-federation pack: data only; the core works on it alone.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, kinds, others, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::grant::roles::ADMIN;
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version,
    Words, act_power_name,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 4, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Three tables of the pack's own: ids, places and states, no key record and no word of content. NONE declares a
    // shared reader rule: each is read by this pack's own verbs alone, and a pack that lists one in `hears` is
    // handed no row of it (a kind read by "the readers of its sources" is given to every pack that hears it; a
    // link is the Owner's). An offer is written from the row of each project its shares name (each is a project
    // the act was shown, or the make was refused), a
    // link from its person's row: the lineage brings the erase of the source to the row, with the body switched
    // off. An invite holds a hash and a state, no id of a person or a place; one made at a project is written from
    // that project's row, one at the vault's own level from nothing.
    d.kinds = vec![
        KindDecl::new(kinds::OFFER, kinds::OFFER, Shape::Table)
            .goes_with(&[others::PROJECT])
            .both_stand(),
        KindDecl::new(kinds::INVITE, kinds::INVITE, Shape::Table)
            .goes_with(&[others::PROJECT])
            .both_stand(),
        KindDecl::new(kinds::PERSON_LINK, kinds::PERSON_LINK, Shape::Table)
            .goes_with(&[others::PERSON])
            .both_stand(),
    ];
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    // Only the nine live Owner branches can open. Grant's pact acts have no key here.
    d.act_powers = vec![
        ActPowerDecl::open(verbs::READ),
        ActPowerDecl::open(verbs::OFFER_WITHDRAW),
        ActPowerDecl::open(verbs::INVITE_REVOKE),
        ActPowerDecl::open(verbs::LINK_REMOVE),
        ActPowerDecl::shut(verbs::OFFER_MAKE, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::INVITE_MAKE, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::INVITE_REDEEM, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::LINK_PUT, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::LINK_CONFIRM, Loss::SecretLeaving),
    ];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: vec![RolePreset {
            role: ADMIN,
            powers: [
                verbs::READ,
                verbs::OFFER_WITHDRAW,
                verbs::INVITE_REVOKE,
                verbs::LINK_REMOVE,
            ]
            .into_iter()
            .map(|v| act_power_name(v.as_str()).expect("fed act power"))
            .collect(),
        }],
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    // Every write of this build changes rows of the pack's own and nothing else: nothing leaves the vault, so no
    // write is a send. NO write names an undo by a verb: a call that finds its row standing writes nothing
    // (`changed: false` in its answer), and the core reads a declared undo for the verb, before the body ran, so
    // the undo of such a call would take the row an EARLIER act wrote. Until an undo can be bound to the change
    // it undoes, each names none (it holds on silence), and the Owner takes a row back by hand: an offer or a
    // draft by `fed.offer.withdraw`, an invite by `fed.invite.revoke`, a link by `fed.link.remove`.
    let write = |name: Name, input: Name, output: Name| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )
    };
    vec![
        write(verbs::OFFER_MAKE, form::OFFER_ARGS, form::OFFER_ANSWER),
        // A withdrawal drops what each side shows from the offer's row: the only copy the vault
        // keeps. The same terms made again open the same offer, but only a caller who still has them can: one-way,
        // data with no copy, and the class of an act that deletes items (a policy on deleting governs it).
        VerbDecl {
            losses: vec![Loss::DataWithNoCopy],
            ..VerbDecl::write(
                verbs::OFFER_WITHDRAW,
                form::OFFER_REF,
                form::OFFER_ANSWER,
                DELETE_ITEMS,
                Undo::OneWay,
                &[EFFECT_ROWS],
            )
        },
        write(verbs::INVITE_MAKE, form::INVITE_REF, form::INVITE_ANSWER),
        write(verbs::INVITE_REVOKE, form::INVITE_REF, form::INVITE_ANSWER),
        // The PREPARATION of a local draft from a link the Owner was handed: nothing of the link is verified (not
        // where it came from, not that its invite lives) before the way in for another vault's rows (need G59).
        // It writes only where it opens a draft.
        write(verbs::INVITE_REDEEM, form::REDEEM_ARGS, form::OFFER_ANSWER),
        // CLOSED: each needs one of Grant's signed acts of a pact. A READ that refuses: a read is never held, so no
        // hold keeps its frame, and it writes nothing.
        VerbDecl::read(verbs::ACCEPT, form::ACCEPT_ARGS, form::NOTHING),
        VerbDecl::read(verbs::END, form::END_ARGS, form::NOTHING),
        write(verbs::LINK_PUT, form::LINK_ARGS, form::LINK_ANSWER),
        // No verb takes this side's yes back to proposed, and a removed link put again is proposed, not what it was.
        write(verbs::LINK_CONFIRM, form::LINK_ARGS, form::LINK_ANSWER),
        write(verbs::LINK_REMOVE, form::LINK_ARGS, form::LINK_ANSWER),
        VerbDecl::read(verbs::READ, form::NOTHING, form::READ_ANSWER),
    ]
}
