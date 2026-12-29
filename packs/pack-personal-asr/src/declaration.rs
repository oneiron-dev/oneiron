//! The declaration of the asr pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::slot_forms::names as slot_form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, other, ports, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// One hour in milliseconds: the default cadence of each job.
pub const HOUR_MS: u64 = 3_600_000;

/// Labelled minutes of the training split before a run is due (the brief, section 2).
pub const TUNE_MIN_MINUTES_DEFAULT: i64 = 30;

/// The role the teacher's `model.transcribe` is bound to by default: another role than the person's own, so this
/// pack's own offer never labels its own training clips.
pub const TEACHER_ROLE_DEFAULT: &str = "asr_teacher";

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    let job = |verb: Name, every: Name| JobDecl::new(verb, When::Setting(every)).on_the_home_machine().may_be_taken_again();
    d.jobs = vec![
        job(verbs::LABEL_OWED, keys::LABEL_OWED_EVERY),
        job(verbs::TUNE_DUE, keys::TUNE_DUE_EVERY),
        job(verbs::RUN_SETTLE, keys::RUN_SETTLE_EVERY),
    ];
    d.ports_offered = vec![runtime_port()];
    d.ports_filled = vec![other::SLOT];
    d.words = Words {
        purposes: vec![Name::new(crate::rows::CLIP_PURPOSE.as_str()), Name::new(crate::rows::RUN_PURPOSE.as_str())],
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The jobs' own powers, the slot's two entries, and the verbs of other packs the jobs call inside their acts.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::LABEL_OWED, verbs::TUNE_DUE, verbs::RUN_SETTLE, verbs::SLOT_SERVE, verbs::SLOT_DESCRIBE, other::OFFERS, other::ATTEMPT_FREE_UNKEPT,
            other::GPU_WORKLOAD_READ, other::GPU_WORKLOAD_PIN,
            other::GPU_ORDER_PLACE, other::GPU_ORDER_READ, other::GPU_OUTPUT_READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The four kinds: plain tables of the pack's own, keyed by the person, going with that person's erase.
fn declared_kinds() -> Vec<KindDecl> {
    let personal = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).goes_with(&[other::PERSON]);
    vec![
        personal(kinds::CLIP),
        personal(kinds::LABEL).both_stand(),
        personal(kinds::ADAPTER).both_stand(),
        personal(kinds::RUN),
    ]
}

/// The port a host fills with the machine's model runtime (need ASR-N1). Both operations stay inside the vault.
fn runtime_port() -> PortDecl {
    PortDecl::new(ports::RUNTIME, form::DECODE_ASKED, form::DECODED)
        .with(PortOperation::new(ports::RUNTIME_DECODE, Reach::Inside, form::DECODE_ASKED, form::DECODED))
        .with(PortOperation::new(ports::RUNTIME_DESCRIBE, Reach::Inside, form::NOTHING, form::RUNTIME_DESCRIBED))
}

/// The verbs. A write answers ids, counts and states, never a clip's words; the slot's serve answers the
/// transcript and is not kept.
fn declared_verbs() -> Vec<VerbDecl> {
    let rows = [EFFECT_ROWS];
    let write = |name, input, output, undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &rows);
    // A job's verb is reversible work: its rows are put again at the next firing. In no role preset: by hand only
    // the Owner calls it, and then the body reads only the rows inside the call's place.
    let job = |name| VerbDecl::write(name, form::NOTHING, form::JOB_DONE, REVERSIBLE_WORK, Undo::Unstated, &rows);
    let decode = |verb: VerbDecl| verb.calling(ports::RUNTIME, ports::RUNTIME_DECODE);
    // A write, as the hub's page asks of this filler; it writes no row, but the core refuses a write that names no
    // effect (`pack.write_without_effect`), so it names the pack's one effect.
    let mut serve = VerbDecl::write(verbs::SLOT_SERVE, slot_form::SLOT_REQUEST, slot_form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &rows)
        .filling(other::SLOT, other::SLOT_SERVE)
        .calling(ports::RUNTIME, ports::RUNTIME_DECODE);
    // The transcript is that person's words: the Gate keeps no answer of it (the hub's page, part 1, line 1).
    serve.answer_not_kept = true;
    vec![
        // A kept clip is taken back whole by `asr.clip.drop`.
        write(verbs::CLIP_KEEP, form::CLIP_KEEP_ARGS, form::CLIP_KEPT, Undo::ByVerb { verb: verbs::CLIP_DROP }),
        // A dropped clip is made again only from the person's voice: one way.
        write(verbs::CLIP_DROP, form::CLIP_REF, form::CLIP_DROPPED, Undo::OneWay),
        // The replaced label is not kept: no verb brings it back.
        write(verbs::CLIP_CORRECT, form::CLIP_CORRECT_ARGS, form::CLIP_CORRECTED, Undo::Unstated),
        VerbDecl::read(verbs::CLIPS_LIST, form::NOTHING, form::CLIPS_LISTED),
        VerbDecl::read(verbs::VOCABULARY_READ, form::NOTHING, form::VOCABULARY),
        // The order it places is cancelled at `gpu-jobs`; the run's row stays as its record: no undo is named.
        write(verbs::TUNE, form::NOTHING, form::TUNE_ASKED, Undo::Unstated),
        VerbDecl::read(verbs::ADAPTERS_LIST, form::NOTHING, form::ADAPTERS_LISTED),
        // No undo is named: `asr.adapter.back` brings the version before it back in force, but the promoted one is
        // retired (not a candidate again), and a first promotion has no version before it to go back to.
        write(verbs::ADAPTER_PROMOTE, form::ADAPTER_REF, form::IN_FORCE, Undo::Unstated),
        // Going back retires the version in force; promoting it again asks its numbers again: no undo is named.
        write(verbs::ADAPTER_BACK, form::NOTHING, form::IN_FORCE, Undo::Unstated),
        VerbDecl::read(verbs::RUN_READ, form::RUN_REF, form::RUN_SEEN),
        job(verbs::LABEL_OWED),
        job(verbs::TUNE_DUE),
        decode(job(verbs::RUN_SETTLE)),
        serve,
        VerbDecl::read(verbs::SLOT_DESCRIBE, slot_form::NOTHING, slot_form::SLOT_DESCRIBED)
            .filling(other::SLOT, other::SLOT_DESCRIBE)
            .calling(ports::RUNTIME, ports::RUNTIME_DESCRIBE),
    ]
}

/// The Setting keys, each read by code.
fn declared_keys() -> Vec<KeyDecl> {
    let person = [PlaceKind::Vault, PlaceKind::Person];
    let own = [PlaceKind::Person];
    let free = |name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable);
    let absent_int = |name| KeyDecl::new(name, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter).absent(AbsentEnd::Loosest, ValueType::Int);
    let absent_bool = |name| KeyDecl::new(name, Value::Absent, Value::Bool(false), CompareRule::FalseIsStricter).absent(AbsentEnd::Loosest, ValueType::Bool);
    let hourly = Trigger::Every { period_ms: HOUR_MS, first: None }.to_value();
    let every = |name, job| free(name, hourly.clone()).on_change(ChangeHook { jobs_armed_again: vec![job], waits_cleared: Vec::new() });
    vec![
        // The three Bools below PERMIT when true (speech is kept, a promotion happens without the person, a voice
        // leaves the machine): false is their stricter side, and a value that cannot be read reads off. The two of a
        // person's own speech stand AT THE PERSON ALONE: a person's voice is kept, and their adapter promoted without
        // them, only by their own word; no value at the vault, a project or a room turns either on for anyone, and the
        // Owner's value governs his own speech only. Absent by default: absent reads off to the body.
        // One person's choice about their own speech: NORMAL, at their own place. Nothing is kept until they turn it on.
        absent_bool(keys::RETAIN_AUDIO).at(&own),
        free(keys::BASE, Value::Text(String::new())).at(&person),
        free(keys::TUNE_MIN_MINUTES, Value::Int(TUNE_MIN_MINUTES_DEFAULT)).at(&person),
        absent_int(keys::TUNE_RANK).at(&person),
        free(keys::TUNE_WORKLOAD, Value::Text(String::new())),
        free(keys::HOTWORDS_SCORE, Value::Map(BTreeMap::new())).at(&person),
        absent_bool(keys::PROMOTE_AUTO).at(&own),
        // RISKY: it lets a person's voice leave the machine for a teacher's label.
        KeyDecl::new(keys::TEACHER_OUTSIDE, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).risky(),
        // RISKY: it names the code that is handed every person's voice (until a host fills the port, ASR-N1).
        free(keys::RUNTIME_FILLED_BY, Value::Text(String::new())).risky(),
        free(keys::TEACHER_ROLE, Value::Text(TEACHER_ROLE_DEFAULT.to_string())),
        every(keys::LABEL_OWED_EVERY, verbs::LABEL_OWED),
        every(keys::TUNE_DUE_EVERY, verbs::TUNE_DUE),
        every(keys::RUN_SETTLE_EVERY, verbs::RUN_SETTLE),
    ]
}

/// A member holds every verb about their own speech; each acts on the caller's own rows alone.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    let powers = [
        verbs::CLIP_KEEP, verbs::CLIP_DROP, verbs::CLIP_CORRECT, verbs::CLIPS_LIST, verbs::VOCABULARY_READ, verbs::TUNE,
        verbs::ADAPTERS_LIST, verbs::ADAPTER_PROMOTE, verbs::ADAPTER_BACK, verbs::RUN_READ,
    ];
    vec![RolePreset { role: MEMBER, powers: powers.into_iter().collect() }]
}
