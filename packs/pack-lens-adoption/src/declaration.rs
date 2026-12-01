//! The declaration of the lens-adoption pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, UNIT_MODEL_CREDIT, keys, kinds, lens, port, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, GrantAsked, MoneyOut, PayerLine, PlaceFrom, PortDecl, PortOperation, Quote, Reach, RolePreset, Undo, VerbDecl,
    Version,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's bound on an intent's text (the old `LENS_INTENT_MAX_BYTES`).
pub const INTENT_TEXT_MAX: i64 = 16_384;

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
    d.words.role_presets = role_presets();
    // The filler's entry is run under the pack's own Grant: its name is a power the pack asks for itself. The verbs
    // of `lens` its body calls are judged under every holder on the way, the pack too; and `memory.read` for the
    // intent's document and the slot rows its entries read. `lensadopt.select`: the nested selection of a
    // regeneration with `lensadopt.adopt_layout_only` on is judged under the caller AND the pack (CHOICE[adopt-key]);
    // no entry of this pack selects as its own act (it has no job, no hook and no work).
    d.grant_asked = GrantAsked {
        powers: [verbs::FILL_LENS_LIVE, verbs::SELECT, lens::CHECK, lens::PROPOSE, lens::EXPORT, core_pack_api::decls::grant::powers::READ].into_iter().collect(),
    };
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // CHOICE[slot-rows]: the slot is rows of this pack, not a Setting, until a key family exists (G88).
    let slot = KindDecl::new(kinds::SLOT, kinds::SLOT, Shape::Table);
    let mut intent = KindDecl::new(kinds::INTENT, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    intent.indexed = Indexed { words: true, vector: false, graph: false };
    intent.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![slot, intent]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let at_input = |verb: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..verb };
    // A selection is undone by selecting the version before; a clear the same way.
    let select = at_input(VerbDecl::write(verbs::SELECT, form::SELECT_ARGS, form::SLOT_WRITTEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::SELECT }, &fx));
    let clear = at_input(VerbDecl::write(verbs::CLEAR, form::CLEAR_ARGS, form::SLOT_WRITTEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::SELECT }, &fx));
    // The regeneration: the model's credit leaves through the generator; the amount held is the input's maximum and
    // the payer's line is the one the input's frame names. The new version is withdrawn by `lens.withdraw`.
    let mut regen = at_input(
        VerbDecl::write(verbs::REGEN, form::REGEN_ARGS, form::REGENERATED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: lens::WITHDRAW }, &fx)
            .calling(port::GENERATOR, port::GENERATE),
    );
    regen.losses = vec![Loss::MoneyLeaving];
    regen.money = Some(MoneyOut { quote: Quote::Input { unit: UNIT_MODEL_CREDIT }, payer: PayerLine::Input });
    let intent_save =
        at_input(VerbDecl::write(verbs::INTENT_SAVE, form::INTENT_ARGS, form::INTENT_SAVED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::INTENT_SAVE }, &fx));
    let fill = VerbDecl::read(verbs::FILL_LENS_LIVE, form::LIVE_REQUEST, form::LIVE_ANSWER).filling(lens::LIVE_PORT, lens::LIVE_VERSION);
    vec![
        select,
        clear,
        regen,
        intent_save,
        VerbDecl::read(verbs::LIVE, form::SLOT_ARGS, form::LIVE),
        VerbDecl::read(verbs::OFFERS, form::SLOT_ARGS, form::OFFERS),
        VerbDecl::read(verbs::COMPARE, form::COMPARE_ARGS, form::COMPARED),
        fill,
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let off = || Value::Bool(false);
    // CHOICE[adopt-key]: off by default, every regenerated version is an offer; on, a layout-only version goes live in
    // the act that made it, as the caller's own selection (no selection under the pack's own Grant).
    let adopt = KeyDecl::new(keys::ADOPT_LAYOUT_ONLY, off(), off(), CompareRule::NotComparable);
    let own = KeyDecl::new(keys::SELECT_OWN_PROPOSAL, off(), off(), CompareRule::NotComparable);
    let intent_max = KeyDecl::new(keys::INTENT_TEXT_MAX, Value::Int(INTENT_TEXT_MAX), Value::Int(INTENT_TEXT_MAX), CompareRule::SmallerIsStricter);
    let generator = KeyDecl::new(keys::GENERATOR_FILLER, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable);
    vec![adopt, own, intent_max, generator]
}

fn role_presets() -> Vec<RolePreset> {
    // CHOICE[agent-select]: the old switch `lens.slot.agent_select` is not carried; an agent selects when its Grant
    // names `lensadopt.select`, and there is no second way to be allowed.
    let reads = [verbs::LIVE, verbs::OFFERS, verbs::COMPARE];
    let member: Vec<Name> = [verbs::REGEN, verbs::INTENT_SAVE].into_iter().chain(reads.clone()).collect();
    let admin: Vec<Name> = [verbs::SELECT, verbs::CLEAR].into_iter().chain(member.clone()).collect();
    vec![
        RolePreset { role: roles::ADMIN, powers: admin },
        RolePreset { role: roles::MEMBER, powers: member.clone() },
        RolePreset { role: roles::DELEGATE, powers: member },
    ]
}
