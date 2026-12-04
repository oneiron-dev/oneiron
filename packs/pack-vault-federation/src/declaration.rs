//! The declaration of the vault-federation pack: data only; the core works on it alone.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, others, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Three tables of the pack's own: ids, key records, places and states, no word of content. No erase reaches an
    // offer or an invite, and neither holds a person's id. A link is keyed under its person and written from that
    // person's row: it goes with the person's erase, and the body's view gives it only to a reader of that row.
    d.kinds = vec![
        KindDecl::new(kinds::OFFER, kinds::OFFER, Shape::Table),
        KindDecl::new(kinds::INVITE, kinds::INVITE, Shape::Table),
        KindDecl::new(kinds::PERSON_LINK, kinds::PERSON_LINK, Shape::Table).read_by(ReaderRule::ReadersOfSources).goes_with(&[others::PERSON]),
    ];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // No role preset: the Owner holds every power by his own proof, and nobody else holds one of this pack's.
    d.words = Words { purposes: Vec::new(), receipt_words: Vec::new(), error_words: words::ALL.to_vec(), role_presets: Vec::new() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    // Every write of this build changes rows of the pack's own and nothing else: nothing leaves the vault, so no
    // write is a send. A verb names an undo only where that verb really takes it back.
    let write = |name: Name, input: Name, output: Name, undo: Name| VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::ByVerb { verb: undo }, &[EFFECT_ROWS]);
    vec![
        write(verbs::OFFER_MAKE, form::OFFER_ARGS, form::OFFER_ANSWER, verbs::OFFER_WITHDRAW),
        // A withdrawal drops what each side shows and both key records from the offer's row: the only copy the vault
        // keeps. The same terms made again open the same offer, but only a caller who still has them can: one-way.
        VerbDecl { losses: vec![Loss::DataWithNoCopy], ..VerbDecl::write(verbs::OFFER_WITHDRAW, form::OFFER_REF, form::OFFER_ANSWER, REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_ROWS]) },
        write(verbs::INVITE_MAKE, form::INVITE_REF, form::INVITE_ANSWER, verbs::INVITE_REVOKE),
        write(verbs::INVITE_REVOKE, form::INVITE_REF, form::INVITE_ANSWER, verbs::INVITE_MAKE),
        write(verbs::INVITE_REDEEM, form::REDEEM_ARGS, form::OFFER_ANSWER, verbs::OFFER_WITHDRAW),
        // CLOSED: each needs one of Grant's signed acts of a pact. A READ that refuses: a read is never held, so no
        // hold keeps its frame, and it writes nothing.
        VerbDecl::read(verbs::ACCEPT, form::ACCEPT_ARGS, form::NOTHING),
        VerbDecl::read(verbs::END, form::END_ARGS, form::NOTHING),
        write(verbs::LINK_PUT, form::LINK_ARGS, form::LINK_ANSWER, verbs::LINK_REMOVE),
        // No verb takes a confirmation back to proposed, and a removed link put again is proposed, not what it
        // was: neither names an undo.
        VerbDecl::write(verbs::LINK_CONFIRM, form::LINK_ARGS, form::LINK_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]),
        VerbDecl::write(verbs::LINK_REMOVE, form::LINK_ARGS, form::LINK_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]),
        VerbDecl::read(verbs::READ, form::NOTHING, form::READ_ANSWER),
    ]
}

/// The Settings (the pack brief, section 2), each at the vault with today's value as its default. The three RISKY
/// keys are on, and on is their strictest value.
fn declared_keys() -> Vec<KeyDecl> {
    let risky_on = |name: Name| KeyDecl::new(name, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).at(&[PlaceKind::Vault]).risky();
    let normal = |name: Name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable).at(&[PlaceKind::Vault]);
    vec![
        risky_on(keys::WRAPPER_STRIPS_VAULT_SHAPE),
        risky_on(keys::RECEIVED_STAYS_FOREIGN),
        risky_on(keys::PEER_DELETE_ONLY_OWN_DELIVERY),
        normal(keys::UNSEND_REPLY, Value::Name(Name::new("ask"))),
        // 7 days of trying (old `crates/oneiron/src/deletion/setting_keys.rs`, lines 24 to 35).
        normal(keys::UNSEND_RETRY_UNTIL_S, Value::Int(crate::unsend::RETRY_UNTIL_S_DEFAULT as i64)),
        normal(keys::STALE_LEFT_OUT, Value::Bool(true)),
        normal(keys::INVITE_ENDS, Value::Name(Name::new("when_revoked_or_ended"))),
    ]
}
