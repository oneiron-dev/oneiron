//! The declaration of the compliance pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, HOOK_BEFORE_SEND, PACK, keys, kinds, sends, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, WIDEN_OTHERS_GRANT};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// The seed rows, as the old code shipped them (31 rows). Landed through `compliance.rules.tighten` until the
/// core lands a pack's file at the install (G93).
pub const SEED_JSON: &[u8] = include_bytes!("../seed_v1.json");

/// Today's values of the dials, read from the seed (`seed_v1.json`), each a Setting's default.
pub const STRICT_PLACE_DEFAULT: &str = "EU/DE";
pub const PLACE_FLOOR_DEFAULT: i64 = 700;
pub const VERIFIED_MAX_AGE_SECS_DEFAULT: i64 = 31_536_000;
pub const COMPLAINT_PAUSE_PPM_DEFAULT: i64 = 3_000;

/// Memory's own verb that closes a claim (`memory.withdraw_claim`): named as the undo of a stated claim. The body
/// does not call it: it withdraws by Memory's move of the same name.
pub(crate) const WITHDRAW_CLAIM: Name = Name::new("memory.withdraw_claim");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.hooks = vec![before_send_hook()];
    d.words = Words { purposes: Vec::new(), receipt_words: words::RECEIPTS.to_vec(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    // What the pack asks for itself, and why. `mail.message.send`: the core runs a blocking hook only for an act
    // its pack's own Grant reaches, and refuses the install of one that does not ask the verb's power. The pack
    // sends nothing: no code of it calls a send (a test holds this). `memory.read`: the claims that stand on a
    // person. Nothing that writes: a claim is withdrawn by Memory's own move inside the caller's act, and the
    // body calls no verb of the core.
    d.grant_asked = GrantAsked { powers: [core_pack_api::decls::grant::powers::READ, sends::MAIL_SEND].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("seed_v1.json", SEED_JSON)];
    d
}

pub(crate) fn declared_kinds() -> Vec<KindDecl> {
    // CHOICE[COMP-3]: the rule rows are a kind, not Settings. What decides a send is the row in force, in the
    // pack's own table, which only the pack's verbs write. A rule's WORDS are a Record of Memory's, named by its id
    // from that row: found by the core's search and reached by an erase with this body off. A record that does
    // not show (archived, deleted, erased, withheld) changes no verdict.
    let mut rule = KindDecl::new(kinds::RULE, TABLE_RECORD, Shape::Record);
    rule.indexed = Indexed { words: true, vector: false, graph: false };
    // A Record kind repeats Memory's own list of what goes with an erase (the guide, part 3).
    rule.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let in_force = KindDecl::new(kinds::RULE_IN_FORCE, kinds::TABLE_RULE_IN_FORCE, Shape::Table);
    let claim = |name: Name| {
        let mut k = KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
        k.indexed = Indexed { words: false, vector: false, graph: true };
        k
    };
    vec![
        rule,
        in_force.both_stand(),
        claim(kinds::GOVERNED).both_stand(),
        claim(kinds::BASIS).both_stand(),
        claim(kinds::PLACE).both_stand(),
    ]
}

pub(crate) fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let work = |name, input, output, undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx);
    vec![
        VerbDecl::read(verbs::JUDGE, form::JUDGE_ARGS, form::VERDICTS),
        VerbDecl::read(verbs::RULES_READ, form::RULES_READ_ARGS, form::RULES),
        VerbDecl::read(verbs::COVERAGE, form::COVERAGE_ARGS, form::COVERAGE),
        work(verbs::RULES_TIGHTEN, form::RULES_CHANGE, form::CHANGED, Undo::ByVerb { verb: verbs::RULES_LOOSEN }),
        // A looser row lets every sender do more: an Owner is asked in every mode (G90: a class of its own).
        VerbDecl::write(verbs::RULES_LOOSEN, form::RULES_CHANGE, form::CHANGED, WIDEN_OTHERS_GRANT, Undo::ByVerb { verb: verbs::RULES_TIGHTEN }, &fx),
        // Verifying again with the earlier date puts the row back as it was.
        work(verbs::RULES_VERIFY, form::VERIFY_ARGS, form::VERIFIED, Undo::ByVerb { verb: verbs::RULES_VERIFY }),
        work(verbs::GOVERNED_MARK, form::MARK_ARGS, form::CLAIMED, Undo::ByVerb { verb: verbs::GOVERNED_UNMARK }),
        // Unmark withdraws the claim by Memory's own move, inside its act.
        work(verbs::GOVERNED_UNMARK, form::UNMARK_ARGS, form::CLAIMED, Undo::ByVerb { verb: verbs::GOVERNED_MARK }),
        // A basis and an observed place are taken back by Memory's own verb that closes a claim. That undo closes
        // the NEW claim; it does not bring back a standing claim the put withdrew (put that basis again).
        work(verbs::BASIS_PUT, form::BASIS_ARGS, form::CLAIMED, Undo::ByVerb { verb: WITHDRAW_CLAIM }),
        work(verbs::PLACE_OBSERVE, form::PLACE_ARGS, form::CLAIMED, Undo::ByVerb { verb: WITHDRAW_CLAIM }),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let strict = Value::Text(STRICT_PLACE_DEFAULT.into());
    vec![
        KeyDecl::new(keys::STRICT_PLACE, strict.clone(), strict, CompareRule::NotComparable),
        KeyDecl::new(keys::PLACE_FLOOR, Value::Int(PLACE_FLOOR_DEFAULT), Value::Int(1000), CompareRule::LargerIsStricter).risky(),
        // CHOICE[COMP-2]: a stale row asks; it does not refuse.
        KeyDecl::new(keys::VERIFIED_MAX_AGE_SECS, Value::Int(VERIFIED_MAX_AGE_SECS_DEFAULT), Value::Int(0), CompareRule::SmallerIsStricter).risky(),
        // A mail provider's complaint threshold, kept as a default with that reason (brief, ruling b).
        KeyDecl::new(keys::COMPLAINT_PAUSE_PPM, Value::Int(COMPLAINT_PAUSE_PPM_DEFAULT), Value::Int(0), CompareRule::SmallerIsStricter).risky(),
        KeyDecl::new(keys::CONTACT_WITHOUT_RECORDED_OBJECTION, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter).risky(),
    ]
}

/// The hook before the send verbs, by name (G33 binds it to the class of every send). A verb no pack of the build
/// declares refuses the build (`pack.unknown_reference`): `channels.send` joins when `channels` lands.
fn before_send_hook() -> HookDecl {
    // NAMES[channels]: `sends::CHANNELS_SEND` is not in the selector until the pack `channels` is built.
    let verbs = vec![VerbPattern::Exact(sends::MAIL_SEND)];
    HookDecl {
        name: HOOK_BEFORE_SEND,
        at: HookAt::Before(VerbSelector { verbs, keys: Vec::new() }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Ask, OutcomeKind::AddNote],
    }
}

/// Everyone may read and tighten; the claims are written by the working pack or a person. `loosen` and `verify`
/// are in no preset: the Owner holds them, and a Grant of his may give them.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{GUEST, MEMBER};
    let reads = [verbs::JUDGE, verbs::RULES_READ, verbs::COVERAGE];
    let member = [verbs::RULES_TIGHTEN, verbs::GOVERNED_MARK, verbs::GOVERNED_UNMARK, verbs::BASIS_PUT, verbs::PLACE_OBSERVE];
    vec![
        RolePreset { role: MEMBER, powers: member.into_iter().chain(reads.clone()).collect() },
        RolePreset { role: GUEST, powers: reads.to_vec() },
    ]
}
