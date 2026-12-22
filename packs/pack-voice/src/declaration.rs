//! The declaration of the pack `voice`: everything the core carries it by. Data only. One kind (the row of a live
//! call: ids, a number and a digest), no job, no hook, no port and no request outside: the turns of a call are the
//! pack `talk`'s rows, the speech wires are other packs', and a call's state travels with the caller.

use crate::forms::names as form;
use crate::clauses::{DEFAULT_MIN_WORDS, DEFAULT_PUNCTUATION};
use crate::listen_words::SHIPPED_LISTEN_WORDS;
use crate::{EFFECT_SOUND_HANDED_OUT, PACK, called, keys, kinds, purposes, receipt_words, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, ShownTo, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the old code, each the default of a key (old paths are in `PORTED.md`).
pub mod defaults {
    /// `barge_in_hold`, kept inside 100 to 150 ms by the old session.
    pub const CUT_HOLD_MS: i64 = 120;
    /// `SUSTAINED_INTERRUPTION_HOLD`.
    pub const CUT_SUSTAINED_MS: i64 = 600;
    /// `MAX_SENTENCE_BYTES`.
    pub const CLAUSE_MAX_BYTES: i64 = 8_192;
    /// `MAX_UTTERANCE_SECONDS`.
    pub const UTTERANCE_MAX_SECONDS: i64 = 120;
    /// The call deadline of recall.
    pub const RECALL_DEADLINE_MS: i64 = 100;
    /// Rows asked of recall on unfinished words, and at the end of the speech.
    pub const EARLY_ROWS: i64 = 8;
    pub const FINAL_ROWS: i64 = 32;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The row of a live call: keyed by the person whose call it is, it goes with them; a call's parts run on the
    // machine the call started on, and its row is deleted there when the call ends.
    d.kinds = vec![KindDecl::new(kinds::CALL, kinds::CALL, Shape::Table).goes_with(&[kinds::PERSON]).stays_on_one_machine("a call's parts run on the machine the call started on")];
    d.effects = vec![EffectDecl { name: EFFECT_SOUND_HANDED_OUT, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.words = Words {
        purposes: purposes::ALL.iter().map(|purpose| Name::parse(purpose.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: receipt_words::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        // A member says a text aloud and sees which calls are live. `voice.session` is in no preset: the Owner
        // holds it, and a member starts a call only under a Grant that names it.
        // CHOICE[VOICE-6]: who may start a call is the Grant's; no body checks it.
        role_presets: vec![RolePreset { role: MEMBER, powers: vec![verbs::SAY, verbs::SESSIONS] }],
    };
    // A call this body makes runs with the pack in the chain of holders beside the caller, so the pack's own
    // Grant names each verb of another pack the body calls, and the verb the hub's walk calls inside them (its unkept attempt).
    d.grant_asked = GrantAsked { powers: called::names::ALL_CALLED.iter().cloned().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // The table of outside requests stays empty: this pack makes no request outside the vault.
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    // One part of a call. Reversible work: its one row names the state it last handed out (no word, no sound), and
    // what it starts are nested calls, each judged as its own act. One-way: sound that was played cannot be taken back. It shows to the room's roster,
    // people and contacts, which the frame of every part names. Its answer is sound and words: not kept.
    let session = VerbDecl {
        shows_to: ShownTo::Input { people: true, contacts: true },
        answer_not_kept: true,
        ..VerbDecl::write(verbs::SESSION, form::SESSION_PART, form::SESSION_PARTS, REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_SOUND_HANDED_OUT])
    };
    // A text as sound, to the caller alone. Its answer is sound: not kept.
    let say = VerbDecl { answer_not_kept: true, ..VerbDecl::write(verbs::SAY, form::SAY_ASKED, form::SAID, REVERSIBLE_WORK, Undo::OneWay, &[EFFECT_SOUND_HANDED_OUT]) };
    vec![session, say, VerbDecl::read(verbs::SESSIONS, form::NOTHING, form::SESSIONS_LIVE)]
}

/// Every key is NORMAL: none stands before one of the four losses (the brief's ruling (a)).
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    // A number that is a pace or a bound of a parser: no value is "stricter", an unreadable row reads the default.
    let number = |name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(default), CompareRule::NotComparable);
    let vault_and_project = [PlaceKind::Vault, PlaceKind::Project];
    let listen_words: BTreeMap<String, Value> = SHIPPED_LISTEN_WORDS
        .iter()
        .map(|(language, sounds)| (language.to_string(), Value::List(sounds.iter().map(|s| Value::Text(s.to_string())).collect())))
        .collect();
    let rows: BTreeMap<String, Value> =
        [("early".to_string(), Value::Int(EARLY_ROWS)), ("final".to_string(), Value::Int(FINAL_ROWS))].into_iter().collect();
    vec![
        number(keys::CUT_HOLD, CUT_HOLD_MS),
        number(keys::CUT_SUSTAINED, CUT_SUSTAINED_MS),
        KeyDecl::new(keys::LISTEN_WORDS, Value::Map(listen_words.clone()), Value::Map(listen_words), CompareRule::NotComparable),
        number(keys::CLAUSE_MAX_BYTES, CLAUSE_MAX_BYTES),
        number(keys::UTTERANCE_MAX_SECONDS, UTTERANCE_MAX_SECONDS),
        number(keys::RECALL_DEADLINE, RECALL_DEADLINE_MS),
        KeyDecl::new(keys::EARLY_RECALL_ROWS, Value::Map(rows.clone()), Value::Map(rows), CompareRule::NotComparable),
        // The turns of a call are written by default. OFF is the stricter value: nothing of the call is kept. It
        // is what the body is handed where the Setting cannot be read (a lost default, a row that does not read),
        // and where the vault and a project differ, off holds (the old record: "the choice did not read" kept none).
        KeyDecl::new(keys::TRANSCRIPTS_KEEP, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter).at(&vault_and_project).risky(),
        // The notice a call others hear opens with: on by default, independent of the keeping
        // above. OFF is the stricter value: it is what the body is handed where the Setting cannot
        // be read, and where the vault and a project differ, off holds.
        KeyDecl::new(
            keys::TRANSCRIPTS_ANNOUNCE,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&vault_and_project)
        .risky(),
        // The cadence of the old voice chunker: a clause of a reply ends at one of these marks, or at white space
        // once it holds this many words.
        KeyDecl::new(keys::CLAUSE_PUNCTUATION, Value::Text(DEFAULT_PUNCTUATION.to_string()), Value::Text(DEFAULT_PUNCTUATION.to_string()), CompareRule::NotComparable),
        number(keys::CLAUSE_MIN_WORDS, DEFAULT_MIN_WORDS as i64),
    ]
}
