//! The declaration of storage tiers: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{
    PACK, SHIPPED_POLICY, SHIPPED_POLICY_FILE, effects, keys, kinds, outside, verbs, words,
};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::tier_of::{PAGE, PORT};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version,
};

pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The days a large file or a long body is unused before the shipped policy names it cool.
pub const COOL_AFTER_DAYS: i64 = 90;
/// Below this many bytes nothing moves but by a pin on that one thing: 4 KiB.
pub const SMALLEST_BYTES: i64 = 4 * 1024;
/// CHOICE[STORAGE-1]: the policy runs early at a place once its fill reaches 80 percent of its size. Above it the
/// place is near its end: the copies there can still be made smaller before the place is full, and a page of things
/// handed in that time is told what to let go of while the last fifth is free for what comes in meanwhile.
pub const EARLY_SHARE_PERCENT: i64 = 80;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A pin: a subject (a thing, a project, a World, a kind) and a rule. Ids, names and no word of content.
    d.kinds = vec![KindDecl::new(kinds::PIN, kinds::TABLE_PIN, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: effects::PIN_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_filled = vec![PORT];
    d.words.error_words = words::ERRORS.to_vec();
    d.words.purposes = crate::purpose_names();
    // A member reads the pins and runs a policy dry. Who may pin, and who may set the tiers and the policy, is the
    // Grant's to say: the Owner gives the two writes and the Settings to whom he wants. No approval, no review.
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![verbs::PINS, verbs::PREVIEW],
    }];
    // The Grant it asks for itself: the entry the core asks (`store.tier_of`), the core's read power (to read the
    // kept `memory.record` that `storage.policy` names), and Code Mode's read, which runs the policy. The pins are
    // rows of its own plain table, given to its own act whole.
    d.grant_asked.powers = [
        verbs::TIER_FOR_THE_CORE,
        powers::READ,
        outside::CODEMODE_VIEW,
    ]
    .into_iter()
    .collect();
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(SHIPPED_POLICY_FILE, SHIPPED_POLICY.as_bytes()),
    ];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let pin_rows = [effects::PIN_ROWS];
    vec![
        // A pin on a subject replaces the one there: no verb puts the one before back by itself (`storage.pin.put`
        // with the rule `storage.pins` showed does), so no undo is named.
        VerbDecl::write(
            verbs::PIN_PUT,
            form::PIN,
            form::PIN_PUT,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &pin_rows,
        ),
        VerbDecl::write(
            verbs::PIN_DROP,
            form::PIN_ON,
            form::PIN_DROPPED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &pin_rows,
        ),
        VerbDecl::read(verbs::PINS, form::PINS_ASKED, form::PINS),
        // The one entry of the core's port, `storage.tier_for_the_core`: the core hands a page, and is told the pairs
        // of each thing that moves. The people's report `storage.where` is not declared until it can answer.
        VerbDecl::read(verbs::TIER_FOR_THE_CORE, form::ASKED, form::TOLD).filling(PORT, PAGE),
        VerbDecl::read(verbs::PREVIEW, form::PREVIEW_ASKED, form::PREVIEW),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let here = [PlaceKind::Vault, PlaceKind::Machine];
    let key = |name, value: Value| {
        KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable).at(&here)
    };
    vec![
        key(keys::TIERS, crate::tiers::Tiers::shipped().to_value()),
        key(keys::COOL_AFTER_DAYS, Value::Int(COOL_AFTER_DAYS)),
        key(keys::SMALLEST_BYTES, Value::Int(SMALLEST_BYTES)),
        key(keys::EARLY_SHARE, Value::Int(EARLY_SHARE_PERCENT)),
        // Empty: the shipped policy, `src/policies/by_last_use.js`. Otherwise: the hex id of a kept `memory.record`
        // holding the policy's JavaScript.
        key(keys::POLICY, Value::Text(String::new())),
    ]
}
