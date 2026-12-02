//! The declaration of the trusted-contact pack: data only; the core works on it alone.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, others, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles::{DELEGATE, GUEST, MEMBER};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, RolePreset, ShownTo, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's value of `trust.retry.after`: the 60 seconds of old `crates/oneiron/src/outbound/retry_edge.rs`.
pub const RETRY_AFTER_SECONDS: i64 = 60;

/// `talk.turn.post`'s power. NAMES[talk]: `briefs/talk.md` section 2 says "power `talk.post`", but a power is
/// declared only by a verb of that name (an install names no other), so the power is the verb's own name.
pub const TALK_POST_POWER: Name = others::TALK_TURN_POST;

pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
pub const SKILL_TEXT: &[u8] = include_bytes!("../skills/offer-trusted-contact/SKILL.md");
// CHOICE[trust-9]: the fixed words are files of the pack and not a Setting.
pub const WORDS_EN: &[u8] = include_bytes!("../words/en.txt");
pub const WORDS_JA: &[u8] = include_bytes!("../words/ja.txt");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // A relation: keyed under its person and written from its contact's row; read by whoever reaches its place AND
    // reads the contact's row (fewer readers than anyone in the place; "the two parties and nobody else" is no rule
    // of the core: TRUST-N1), and taken by an erase of either party. A notice: keyed under its relation, read by
    // the readers of its sources (the `egress.help` row and the relation) and taken by an erase of either source
    // and of the person.
    d.kinds = vec![
        KindDecl::new(kinds::RELATION, kinds::RELATION, Shape::Table).read_by(ReaderRule::ReadersOfSources).goes_with(&[others::PERSON, others::CONTACT]),
        KindDecl::new(kinds::NOTICE, kinds::NOTICE, Shape::Table).read_by(ReaderRule::ReadersOfSources).goes_with(&[others::PERSON]),
    ];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    // A wait, at the vault alone: the jobs that read it fire at the vault's level.
    d.keys = vec![KeyDecl::new(keys::RETRY_AFTER, Value::Int(RETRY_AFTER_SECONDS), Value::Int(RETRY_AFTER_SECONDS), CompareRule::NotComparable)];
    d.hears = vec![others::EGRESS_HELP];
    d.jobs = vec![
        JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD),
        JobDecl::new(verbs::NOTIFY, When::PerArming).at_its_subject().under_power(verbs::NOTIFY),
        JobDecl::new(verbs::SETTLE, When::PerArming).at_its_subject().under_power(verbs::SETTLE),
    ];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: its own three entries, Memory's read (its view of the heard rows), and the
    // nested verbs of the send. This Grant alone sends nothing: each notice is a send that the Gate asks about.
    d.grant_asked.powers = [verbs::HEARD, verbs::NOTIFY, verbs::SETTLE, READ, others::CHANNELS_SEND, TALK_POST_POWER, others::PERSONA_EXPRESSION_GET, others::CHANNELS_READ]
        .into_iter()
        .collect();
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("skills/offer-trusted-contact/SKILL.md", SKILL_TEXT),
        FileDecl::of("words/en.txt", WORDS_EN),
        FileDecl::of("words/ja.txt", WORDS_JA),
    ];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx);
    let core_only = |name: Name, input: Name, output: Name, class: Name, undo: Undo| VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(name, input, output, class, undo, &fx) };
    // The undo of name and accept is end; the undo of end is a naming again, which is a new version that needs a
    // new acceptance (the brief, section 2).
    let name = write(verbs::NAME, form::NAME_ARGS, form::RELATION_ANSWER, Undo::ByVerb { verb: verbs::END });
    let accept = write(verbs::ACCEPT, form::ACCEPT_ARGS, form::RELATION_ANSWER, Undo::ByVerb { verb: verbs::END });
    let end = write(verbs::END, form::RELATION_REF, form::RELATION_ANSWER, Undo::ByVerb { verb: verbs::NAME });
    // A ref and no text; closed until a nested call can be bound to its source row (TRUST-N4). It writes nothing
    // today; a write is declared with an effect it can reach (`pack.write_without_effect` otherwise).
    let propose = write(verbs::PROPOSE, form::PROPOSE_ARGS, form::PROPOSED, Undo::Unstated);
    // The send of one notice: the pack's own act at the notice's place, shown to the relation's contact. A send asks
    // every time unless a row of the Owner's says otherwise; "just tell" is the person's Grant (need G146).
    // An armed job's verb is one the Gate's firing reaches by its name (the guide, part 3): it is NOT an entry only
    // the core calls (the Gate admits those for the hearing, an outcome and a try of work, never for a firing). What
    // keeps a person or an agent out is the body: any act but the pack's own is refused (`trust.not_own_act`).
    let notify = VerbDecl {
        // A channel that charges takes its hold at `channels.send` on the payer's line (sentence 8), not here.
        losses: vec![Loss::SecretLeaving],
        shows_to: ShownTo::Input { people: false, contacts: true },
        ..VerbDecl::write(verbs::NOTIFY, form::NOTHING, form::NOTICE_ANSWER, OUTBOUND_SEND, Undo::OneWay, &fx)
    };
    // The entry that hears and the settling job stage and settle rows; neither sends, neither is held: the entry
    // that hears is the core's alone, the settling job is the pack's own reversible work (it goes with no ask).
    let heard = core_only(verbs::HEARD, form::NOTHING, form::HEARD_COUNT, STANDING_GRANT_WORK, Undo::Unstated);
    let settle = VerbDecl::write(verbs::SETTLE, form::NOTHING, form::NOTICE_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &fx);
    vec![name, accept, end, VerbDecl::read(verbs::LIST, form::NOTHING, form::RELATIONS), propose, notify, heard, settle]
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
