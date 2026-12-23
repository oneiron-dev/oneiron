//! The declaration of the speaker pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_PRINT_ROWS, EFFECT_ROSTER_ROWS, PACK, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, ChangeHook, CompareRule, KeyDecl, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// One day in milliseconds: the default cadence of the expiry job.
pub const DAY_MS: u64 = 86_400_000;

/// Today's known-speaker threshold, 0.65, in thousandths (old `voice_identity/types.rs`, `VOICE_MATCH_THRESHOLD_DEFAULT`).
pub const MATCH_KNOWN_DEFAULT: i64 = 650;
/// The bounds today's engine reads the known threshold inside: 0.55 to 0.75 (`VOICE_MATCH_THRESHOLD_MIN`, `_MAX`).
pub const MATCH_KNOWN_MIN: i64 = 550;
pub const MATCH_KNOWN_MAX: i64 = 750;
/// Today's link threshold of unknown voices, 0.7 (old `voice_host/speaker_match.rs`, `LIVE_RESIDUAL_THRESHOLD`).
pub const CLUSTER_LINK_DEFAULT: i64 = 700;
/// Languages a print's samples must span to be calibrated (old `VOICE_CALIBRATION_MIN_LANGUAGES`).
pub const CALIBRATION_MIN_LANGUAGES_DEFAULT: i64 = 2;

/// The core's kinds of the row a print is about, a person or a contact: a print goes with the erase of either.
pub const ABOUT_KINDS: [&str; 2] = ["people.person", "memory.contact"];

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_PRINT_ROWS, guarded: false }, EffectDecl { name: EFFECT_ROSTER_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // Wanted once in the vault; a run whose lease ran out may be taken again.
    d.jobs = vec![JobDecl::new(verbs::EXPIRE, When::Setting(keys::EXPIRE_EVERY)).on_the_home_machine().may_be_taken_again()];
    d.words = Words { purposes: vec![Name::new(crate::print::SPACE_PURPOSE.as_str()), Name::new(crate::print::ENROLMENT_PURPOSE.as_str())], receipt_words: Vec::new(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    // The job's own power, and the core's read so that its view shows the prints it judges.
    d.grant_asked = GrantAsked { powers: [verbs::EXPIRE, core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The two kinds, each a plain table of the pack's own.
fn declared_kinds() -> Vec<KindDecl> {
    // A print travels with its vault. It is keyed by its subject's id and goes with the erase of the row that id
    // names, a person or a contact. Who reads it and the machines the owner names for it are open needs (G95, G107).
    let print = KindDecl::new(kinds::PRINT, kinds::PRINT, Shape::Table).goes_with(&ABOUT_KINDS.map(Name::new));
    // A roster holds no vector and no score; it travels with the session it names.
    let roster = KindDecl::new(kinds::ROSTER, kinds::ROSTER, Shape::Table);
    vec![print.both_stand(), roster.both_stand()]
}

/// The verbs. A write answers ids, counts and states; a match answers no score and is not kept.
fn declared_verbs() -> Vec<VerbDecl> {
    let print_rows = [EFFECT_PRINT_ROWS];
    let roster_rows = [EFFECT_ROSTER_ROWS];
    vec![
        // An enrolment replaces the subject's print whole, and no verb brings the replaced print back: one way. A
        // first print is taken away again by `speaker.forget` (the caller's own) or `speaker.forget.other`.
        VerbDecl::write(verbs::ENROLL, form::ENROLL_ARGS, form::ENROLLED, REVERSIBLE_WORK, Undo::OneWay, &print_rows),
        VerbDecl { answer_not_kept: true, ..VerbDecl::read(verbs::MATCH, form::MATCH_ARGS, form::MATCHED) },
        // No way back is named: the roster keeps no vector and no verb reads its segments, so a second put brings
        // the earlier roster back only for a caller who kept that run's vectors, and never a departure or a revision.
        VerbDecl::write(verbs::ROSTER_PUT, form::ROSTER_PUT_ARGS, form::ROSTER_PUT, REVERSIBLE_WORK, Undo::Unstated, &roster_rows),
        VerbDecl::read(verbs::ROSTER_ENTERED, form::ENTERED_ARGS, form::ENTERED),
        // A deleted print is made again only from the person's voice: one way.
        VerbDecl::write(verbs::FORGET, form::FORGET_ARGS, form::FORGOTTEN, REVERSIBLE_WORK, Undo::OneWay, &print_rows),
        // CHOICE[SPKR-forget-other]: until one verb is free for its subject and an Owner's for another (G82), a print
        // of another subject is deleted by this second verb. It is in no role preset, so the Gate gives it to the
        // Owner alone until he gives it; it deletes an item for good, and is declared so.
        VerbDecl::write(verbs::FORGET_OTHER, form::FORGET_OTHER_ARGS, form::FORGOTTEN, DELETE_ITEMS, Undo::OneWay, &print_rows),
        // No way back is named: clearing the end also clears an end this act did not set, and once the keeping time
        // ran out the print is gone and no call brings it back.
        VerbDecl::write(verbs::RELATIONSHIP_END, form::END_ARGS, form::ENDED, REVERSIBLE_WORK, Undo::Unstated, &print_rows),
        VerbDecl::write(verbs::EXPIRE, form::EXPIRE_ARGS, form::EXPIRED, REVERSIBLE_WORK, Undo::OneWay, &print_rows),
        // In no role preset: the Owner's read of the releases his third parties' prints still owe.
        VerbDecl::read(verbs::RELEASE_OWED, form::RELEASE_OWED_ARGS, form::RELEASES_OWED),
    ]
}

/// The Setting keys. Every number of the old code is a key whose default is today's value.
fn declared_keys() -> Vec<KeyDecl> {
    // Risky: the accepted page gives this switch to the Owner of a vault he hosts himself, and to nobody else.
    let needs_yes = KeyDecl::new(keys::ENROLL_NEEDS_YES, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky();
    // CHOICE[SPKR-6]: the rule row of the place, read as old `enrollment_law.rs` read a law. No row (absent, the
    // default; it makes nothing wait, so it stands at the loose end): a third party's print is stored and owes a
    // release. A row that says none is asked: nothing is owed. A row that asks: the enrolment waits for the
    // release. Risky: it guards another person's voice data, so a member does not switch it off.
    let release = KeyDecl::new(keys::ENROLL_RELEASE_ASKED, Value::Absent, Value::Bool(true), CompareRule::TrueIsStricter)
        .absent(AbsentEnd::Loosest, ValueType::Bool)
        .risky();
    // CHOICE[SPKR-3]: no default keeping time; with none set no print is dropped by a clock.
    let keep = KeyDecl::new(keys::PRINT_KEEP_AFTER_END, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter)
        .absent(AbsentEnd::Loosest, ValueType::Int);
    let known = KeyDecl::new(keys::MATCH_KNOWN, Value::Int(MATCH_KNOWN_DEFAULT), Value::Int(MATCH_KNOWN_MAX), CompareRule::LargerIsStricter);
    // Joining unknown voices names no one: neither value is stricter.
    let link = KeyDecl::new(keys::CLUSTER_LINK, Value::Int(CLUSTER_LINK_DEFAULT), Value::Int(CLUSTER_LINK_DEFAULT), CompareRule::NotComparable);
    let languages = KeyDecl::new(
        keys::CALIBRATION_MIN_LANGUAGES,
        Value::Int(CALIBRATION_MIN_LANGUAGES_DEFAULT),
        Value::Int(CALIBRATION_MIN_LANGUAGES_DEFAULT),
        CompareRule::NotComparable,
    );
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    let every = KeyDecl::new(keys::EXPIRE_EVERY, daily.clone(), daily, CompareRule::NotComparable)
        .on_change(ChangeHook { jobs_armed_again: vec![verbs::EXPIRE], waits_cleared: Vec::new() });
    vec![needs_yes, release, keep, known, link, languages, every]
}

/// A member holds forget (their own print), match, the roster's put and its read of entries; `speaker.forget.other`,
/// `speaker.relationship.end` and `speaker.release.owed` are in no preset. CHOICE[SPKR-4]: only the Owner's own print by default, so
/// `speaker.enroll` is the Owner's until he gives it by a Grant; the key `speaker.enroll.who` of the brief is not
/// declared, because a body cannot tell the Owner (need SPKR-N1 in CORE-CHANGE-REQUESTS.md).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    let powers: Vec<Name> = vec![verbs::FORGET, verbs::MATCH, verbs::ROSTER_PUT, verbs::ROSTER_ENTERED];
    vec![RolePreset { role: MEMBER, powers: powers.into_iter().collect() }]
}
