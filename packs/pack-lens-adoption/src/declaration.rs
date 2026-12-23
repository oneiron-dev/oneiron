//! The declaration of the lens-adoption pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, UNIT_MODEL_CREDIT, keys, kinds, lens, port, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, GrantAsked, MoneyOut, PayerLine, PlaceFrom, PortDecl, PortOperation, Quote, Reach, RolePreset, Undo, VerbDecl,
    Version,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 3, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_offered = vec![
        PortDecl::new(port::GENERATOR, form::GENERATE_REQUEST, form::GENERATED)
            .with(PortOperation::new(port::GENERATE, Reach::Inside, form::GENERATE_REQUEST, form::GENERATED)),
    ];
    d.ports_filled = vec![lens::LIVE_PORT];
    d.words.error_words = words::ALL.to_vec();
    d.words.receipt_words = receipts::ALL.to_vec();
    d.words.role_presets = role_presets();
    // The filler's entry is run under the pack's own Grant: its name is a power the pack asks for itself. The verbs
    // of `lens` its body calls are judged under every holder on the way, the pack too; and `memory.read` for the
    // intent's document and the slot rows its entries read. It asks no `lensadopt.select` and no
    // `lensadopt.regenerate_and_adopt`: no entry of this pack calls a verb that selects.
    d.grant_asked = GrantAsked {
        powers: [verbs::FILL_LENS_LIVE, lens::CHECK, lens::PROPOSE, lens::EXPORT, core_pack_api::decls::grant::powers::READ].into_iter().collect(),
    };
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // CHOICE[slot-rows]: the slot is rows of this pack, not a Setting, until a key family exists (G88).
    let slot = KindDecl::new(kinds::SLOT, kinds::SLOT, Shape::Table);
    let mut intent = KindDecl::new(kinds::INTENT, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    intent.indexed = Indexed { words: true, vector: false, graph: false };
    // The link of a slot to its intent is a row of the pack's own, keyed under the intent and written in the batch
    // that puts it: the erase of the intent takes it (no reader rule: this pack alone reads it).
    intent.erased_with = vec![kinds::INTENT_LINK, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let link = KindDecl::new(kinds::INTENT_LINK, kinds::INTENT_LINK, Shape::Table);
    vec![slot, KindDecl::new(kinds::PROPOSER, kinds::PROPOSER, Shape::Table), intent.both_stand(), link]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let at_input = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    // A clear is undone by selecting the version before: the one who cleared may put back exactly that version,
    // whoever proposed it. A selection names no undo: a first one has no version before it to select again, and a
    // first intent has no text before it.
    let select = at_input(VerbDecl::write(verbs::SELECT, form::SELECT_ARGS, form::SLOT_WRITTEN, classes::REVERSIBLE_WORK, Undo::Unstated, &fx));
    let clear = at_input(VerbDecl::write(verbs::CLEAR, form::CLEAR_ARGS, form::SLOT_WRITTEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::SELECT }, &fx));
    // The regeneration: the model's credit leaves through the generator; the amount held is the input's maximum and
    // the payer's line is the one the input's frame names. It writes a version and an offer and selects nothing, so
    // `lens.withdraw` of the new version takes all of it back: a withdrawn version is no longer offered.
    let paid = |verb: Name, undo: Undo| {
        let mut regen = at_input(VerbDecl::write(verb, form::REGEN_ARGS, form::REGENERATED, classes::REVERSIBLE_WORK, undo, &fx).calling(port::GENERATOR, port::GENERATE));
        regen.losses = vec![Loss::MoneyLeaving];
        regen.money = Some(MoneyOut { quote: Quote::Input { unit: UNIT_MODEL_CREDIT }, payer: PayerLine::Input });
        regen
    };
    // The same regeneration as a power of its own: it may select the version it offers, and `lens` does not
    // withdraw a live version, so it names no undo.
    let (regen, regen_and_adopt) = (paid(verbs::REGEN, Undo::ByVerb { verb: lens::WITHDRAW }), paid(verbs::REGEN_AND_ADOPT, Undo::Unstated));
    let generator_set =
        at_input(VerbDecl::write(verbs::GENERATOR_SET, form::GENERATOR_ARGS, form::SLOT_WRITTEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::GENERATOR_SET }, &fx));
    let intent_save =
        at_input(VerbDecl::write(verbs::INTENT_SAVE, form::INTENT_ARGS, form::INTENT_SAVED, classes::REVERSIBLE_WORK, Undo::Unstated, &fx));
    let fill = VerbDecl::read(verbs::FILL_LENS_LIVE, form::LIVE_REQUEST, form::LIVE_ANSWER).filling(lens::LIVE_PORT, lens::LIVE_VERSION);
    vec![
        select,
        clear,
        regen,
        regen_and_adopt,
        generator_set,
        intent_save,
        VerbDecl::read(verbs::LIVE, form::SLOT_ARGS, form::LIVE),
        VerbDecl::read(verbs::OFFERS, form::SLOT_ARGS, form::OFFERS),
        VerbDecl::read(verbs::COMPARE, form::COMPARE_ARGS, form::COMPARED),
        fill,
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let off = || Value::Bool(false);
    // CHOICE[adopt-key]: on by default, `lensadopt.regenerate_and_adopt` selects a layout-only version in its own act
    // (never under the pack's own Grant: the Gate judged that verb for its caller), and the proposer's own layout-only
    // version passes at their next `lensadopt.select` even where `lensadopt.select_own_proposal` is off. Off, a
    // regenerated version is offered and a call of its own selects it; a row that cannot be read reads as off.
    let adopt = KeyDecl::new(
        keys::ADOPT_LAYOUT_ONLY,
        Value::Bool(true),
        off(),
        CompareRule::NotComparable,
    );
    // On by default (the design ruling of 23 Dec 2026): who proposed a version selects it too, when they hold
    // `lensadopt.select`. Off, someone else than the proposer selects it; a row that cannot be read reads as off.
    let own = KeyDecl::new(
        keys::SELECT_OWN_PROPOSAL,
        Value::Bool(true),
        off(),
        CompareRule::NotComparable,
    );
    // Not set: an intent of any length is saved (the old `LENS_INTENT_MAX_BYTES` refused one over 16,384 bytes).
    let intent_max = KeyDecl::new(
        keys::INTENT_TEXT_MAX,
        Value::Absent,
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .absent(AbsentEnd::Loosest, ValueType::Int);
    vec![adopt, own, intent_max]
}

fn role_presets() -> Vec<RolePreset> {
    // CHOICE[agent-select]: the old switch `lens.slot.agent_select` is not carried; an agent selects when its Grant
    // names `lensadopt.select`, and there is no second way to be allowed.
    let reads = [verbs::LIVE, verbs::OFFERS, verbs::COMPARE];
    let member: Vec<Name> = [verbs::REGEN, verbs::INTENT_SAVE].into_iter().chain(reads.clone()).collect();
    // Who fills the generator is paid by every regeneration's caller: naming it, and adopting in the act that
    // regenerates, are the admin's (the Owner holds every power).
    let admin: Vec<Name> = [verbs::SELECT, verbs::CLEAR, verbs::REGEN_AND_ADOPT, verbs::GENERATOR_SET].into_iter().chain(member.clone()).collect();
    vec![
        RolePreset { role: roles::ADMIN, powers: admin },
        RolePreset { role: roles::MEMBER, powers: member.clone() },
        RolePreset { role: roles::DELEGATE, powers: member },
    ]
}
