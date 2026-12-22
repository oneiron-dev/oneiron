//! The declaration of the delivery pack: one read verb, one hook, five keys, no kind, no job (the brief, section 2).

use crate::forms::{PACE_OVER_WAIT_THEN_WARN, names as form, window_closed, window_fields};
use crate::{HOOK_BEFORE_SEND, PACK, VERB_JUDGE, keys, member_words, notes, sends, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{BodyForm, Declaration, FileDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, RolePreset, VerbDecl, VerbPattern, VerbSelector, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The default of `delivery.repeat.cooldown`: 24 hours (old `outbound_chokepoint/setting_keys.rs`).
// CHOICE[deliv-5]: 24 hours. CHOICE[deliv-floor]: no least value of 3,600 s and no greatest: every guard is a default.
pub const REPEAT_COOLDOWN_SECONDS: i64 = 86_400;

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A read: its answer is not kept and it reaches no effect.
    d.verbs = vec![VerbDecl::read(VERB_JUDGE, form::JUDGE_ARGS, form::JUDGED)];
    d.keys = declared_keys();
    d.hooks = vec![before_send_hook()];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: [notes::ALL, member_words::ALL].concat(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The power to run before each send verb it stands before and nothing else: the hook answers Continue, and the
    // body calls no verb and reads no row (no read of mail's rows: a pack reads another's only through its verb or a port).
    d.grant_asked = GrantAsked { powers: [sends::CHANNELS_SEND, sends::MAIL_SEND].iter().map(core_pack_api::run_before).collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn name(text: &'static str) -> Value {
    Value::Name(Name::new(text))
}

/// Two members of `delivery.window` that hold every minute of the day (UTC): the key's strictest value.
pub fn whole_day() -> Value {
    let half = |from: i64, to: i64| {
        let fields = [(window_fields::FROM, Value::Int(from)), (window_fields::TO, Value::Int(to)), (window_fields::ZONE, Value::Text("UTC".into()))];
        Value::Map(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    };
    Value::List(vec![half(0, 720), half(720, 0)])
}

/// The five keys. All NORMAL (ruling (a)): none stands before one of the four losses.
fn declared_keys() -> Vec<KeyDecl> {
    let vault_person = [PlaceKind::Vault, PlaceKind::Person];
    // A person's own windows; the superset is stricter, so the core reads the union along the places
    // (CHOICE[deliv-3]: none ships). The strictest holds the whole day: a row that cannot be read, or a conflict,
    // reads as "hold", never as "no window".
    let window = KeyDecl::new(keys::WINDOW, Value::List(Vec::new()), whole_day(), CompareRule::SupersetIsStricter)
        .at(&vault_person)
        .risky();
    let closed = KeyDecl::new(keys::WINDOW_CLOSED, name(window_closed::QUIET_THEN_WAIT), name(window_closed::WAIT), CompareRule::NotComparable)
        .at(&vault_person);
    // The larger is stricter: a longer cooldown drops more repeats. 0 is off.
    let cooldown = KeyDecl::new(keys::REPEAT_COOLDOWN, Value::Int(REPEAT_COOLDOWN_SECONDS), Value::Int(i64::MAX), CompareRule::LargerIsStricter)
        .at(&[PlaceKind::Vault])
        .risky();
    // Rows a sender brings, each with its reason; more rows pace more. No strictest can be said: every row names
    // one platform and the platforms are no closed list, so no list of rows paces every send (NOTES.md).
    let pace = KeyDecl::new(keys::PACE, Value::List(Vec::new()), Value::List(Vec::new()), CompareRule::SupersetIsStricter)
        .at(&[PlaceKind::Vault])
        .risky();
    let over = KeyDecl::new(keys::PACE_OVER, name(PACE_OVER_WAIT_THEN_WARN), name(PACE_OVER_WAIT_THEN_WARN), CompareRule::NotComparable)
        .at(&[PlaceKind::Vault]);
    vec![window, closed, cooldown, pace, over]
}

/// The hook before the send verbs, by name (G33: a selector by class is not built); `channels.send` waits until the
/// channels pack is installed. It declares only the outcome its body returns, go on: the note and the hold wait for
/// the receiver's window (G182) and the Ask (G181), the drop of a repeat for the send's content (G33), the quiet form
/// for a Rewrite under the verb's own power. Declaring neither Skip nor Ask, it can stop no act.
fn before_send_hook() -> HookDecl {
    HookDecl {
        name: HOOK_BEFORE_SEND,
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(sends::CHANNELS_SEND), VerbPattern::Exact(sends::MAIL_SEND)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Continue],
    }
}

/// Every member may ask what would happen to a send; about another person the answer is banded.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    vec![RolePreset { role: MEMBER, powers: vec![VERB_JUDGE] }]
}
