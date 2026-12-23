//! The declaration of the trusted-contact pack: data only; the core works on it alone.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, kinds, others, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles::{DELEGATE, GUEST, MEMBER};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
pub const SKILL_TEXT: &[u8] = include_bytes!("../skills/offer-trusted-contact/SKILL.md");
// CHOICE[trust-9]: the fixed words are files of the pack and not a Setting.
pub const WORDS_EN: &[u8] = include_bytes!("../words/en.txt");
pub const WORDS_JA: &[u8] = include_bytes!("../words/ja.txt");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A relation: keyed under its person and written from its contact's row; read by whoever reaches its place AND
    // reads the contact's row. That is WIDER than its two parties: a member at that place who is shown the contact
    // is given the row (a rule of the two parties alone waits for TRUST-N1, G95). Taken by an erase of either party.
    d.kinds = vec![
        KindDecl::new(kinds::RELATION, kinds::RELATION, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources)
            .goes_with(&[others::PERSON, others::CONTACT])
            .both_stand(),
    ];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    // The ONE job that hears: a route to help, and a person's standing (a put-out ends their relations).
    d.hears = vec![others::EGRESS_HELP, others::PERSON];
    d.jobs = vec![JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD)];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: its entry that hears and Memory's read (its view of the heard rows). The
    // send is closed: no power of another pack's verb is asked.
    d.grant_asked.powers = [verbs::HEARD, READ].into_iter().collect();
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("skills/offer-trusted-contact/SKILL.md", SKILL_TEXT),
        FileDecl::of("words/en.txt", WORDS_EN),
        FileDecl::of("words/ja.txt", WORDS_JA),
    ];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    // No verb of the pack undoes another: ending withdraws an agreement and a fresh naming is a NEW agreement that
    // needs a new acceptance; the old acceptance is not revived (PACK.md). Each is `Unstated`.
    let write = |name: Name, input: Name| VerbDecl::write(name, input, form::RELATION_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_ROWS]);
    // `trust.propose` is a READ that refuses (TRUST-N4): a read is never held, so no hold keeps its frame.
    let propose = VerbDecl::read(verbs::PROPOSE, form::PROPOSE_BY_ID, form::NOTHING);
    // The entry that hears is the core's alone and never held; it writes only the end of a relation whose party was
    // put out (the guide, part 3: a write of the standing Grant's work, its undo unstated).
    let heard = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::HEARD, form::NOTHING, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) };
    vec![write(verbs::NAME, form::NAME_BY_IDS), write(verbs::ACCEPT, form::ACCEPT_BY_IDS), write(verbs::END, form::RELATION_BY_IDS), VerbDecl::read(verbs::LIST, form::NOTHING, form::RELATIONS), propose, heard]
}

/// Member and Guest name, end and list (for themselves: a relation sits at the caller's own place); an agent serving
/// a person proposes. Accept is the contact's, by a link bound to the one row (need G16): no role holds it.
fn role_presets() -> Vec<RolePreset> {
    let own = vec![verbs::NAME, verbs::END, verbs::LIST];
    vec![
        RolePreset { role: MEMBER, powers: own.clone() },
        RolePreset { role: GUEST, powers: own },
        RolePreset { role: DELEGATE, powers: vec![verbs::PROPOSE] },
    ]
}
