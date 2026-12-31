//! The checks one declaration must pass alone (DESIGN.md 4.2 and 4.4; step 2, 5.2). The checks
//! that need the other declarations of a build (a name declared by two packs, a reference that
//! does not resolve) are in `build`.

use core_schedule::JobDeclRules;
use core_setting::KeyDeclRules;
use crate::declaration::{Access, BodyForm, Callers, Declaration, HookAt, HostMoment, OutcomeKind, Phase};
use crate::{CORE, CORE_PREFIXES, words};
use core_base::register::{Name, Refusal};
use std::collections::BTreeSet;

mod definitions;

/// The prefixes a declaration's names must sit under: the pack's own name; for the core's own
/// declaration, the names of the notions.
pub fn own_prefixes(decl: &Declaration) -> Vec<Name> {
    if decl.name == CORE { CORE_PREFIXES.to_vec() } else { vec![decl.name.clone()] }
}

/// True when the name is a core notion's, or `core`: no pack may take it.
pub fn is_reserved(name: &Name) -> bool {
    name == &CORE || CORE_PREFIXES.iter().any(|p| name.is_under(p) || p.is_under(name))
}

fn word_allowed(decl: &Declaration, prefixes: &[Name], word: &Name) -> bool {
    if crate::room_binding::is_room_binding_error_word(word) {
        return crate::room_binding::decl_uses_room_binding(decl)
            && !decl.words.receipt_words.contains(word);
    }
    under_own(prefixes, word)
}

pub(crate) fn under_own(prefixes: &[Name], name: &Name) -> bool {
    prefixes.iter().any(|p| name.is_under(p))
}

/// The schema version a declaration was written for, against the build's ([`crate::DECLARATION_FORMAT`]): the
/// build reads its own form and every earlier one it still carries; a later one is refused, naming both, so a
/// field a later build added is never read as something else (card T16). Stored bytes carry it as their first byte
/// (`core_rows::form`); a PACK.md as its `format` field.
pub fn check_format(format: u8) -> Result<(), Refusal> {
    if format == 0 || format > crate::DECLARATION_FORMAT {
        return Err(Refusal::new(
            words::DECLARATION_UNREADABLE,
            format!("the declaration is written for form {format}; this build reads form {} and earlier", crate::DECLARATION_FORMAT),
        ));
    }
    Ok(())
}

/// Checks one declaration (the brief's item 2):
/// - every name it declares sits under the pack's own name;
/// - nothing is declared twice inside it;
/// - a default that refuses work names its carrier (Setting's check, which also checks the key
///   holds together), and every job holds together (Schedule's check);
/// - a verb that can make money leave says how the amount is quoted, and only such a verb does;
/// - the pack declares itself out of no guarded effect: a write names the effects it reaches;
/// - a hook returns only outcomes its phase allows, and a pack with no body declares nothing to run.
/// - a sealed format's purpose is under the pack's own name, is a purpose the pack declares, and is named once.
/// - a definition is kept as a text entity of the pack's own laid out as a tree, and names declared files alone.
/// - a form it declares is under the pack's own name, and is declared once.
/// - it marks verbs and cites kinds under its own name alone, says a mark once, and cites a kind one way.
/// - a kind of file it keeps is made of kinds and a read it declares itself, names three distinct non-empty version fields, and is said once.
///
/// A verb that names no way to be undone is not refused: it holds on silence, and the table of
/// verbs carries that as data (`VerbEntry::holds_on_silence`).
pub fn validate(decl: &Declaration) -> Result<(), Refusal> {
    check_lineage(decl)?;
    let prefixes = own_prefixes(decl);
    let pack = &decl.name;
    let not_own = |sort: &str, name: &Name| {
        Err(Refusal::new(words::NOT_UNDER_OWN_NAME, format!("the pack {pack} declares the {sort} {name}, which is not under its own name")))
    };
    let mut seen = Seen::new(pack);

    for kind in &decl.kinds {
        if !under_own(&prefixes, &kind.name) {
            return not_own("kind", &kind.name);
        }
        // TRIAL[pack-6]: a pack's record, claim or entity lives in Memory's table for its shape (memory-2), so its table may be one of Memory's.
        if !under_own(&prefixes, &kind.table) && !MEMORY_SHAPE_TABLES.contains(&kind.table) {
            return not_own("table", &kind.table);
        }
        seen.once("kind", &kind.name)?;
        // Need G95: only a plain table declares who reads its rows, and a rule the Gate cannot judge yet fits no kind.
        if !kind.reader_rule_fits() {
            return Err(Refusal::new(words::READER_RULE_UNFIT, format!("the pack {pack} declares the kind {} with the reader rule {:?}, which does not fit its shape {:?}", kind.name, kind.readers, kind.shape)));
        }
        // Need G48: ONE layout per kind, pinned with the declaration, and only on an entity whose document is text.
        if !kind.document_layout_fits() {
            return Err(Refusal::new(words::DOCUMENT_LAYOUT_UNFIT, format!("the pack {pack} declares the kind {} with the layout {:?}, which does not fit its shape {:?}", kind.name, kind.document_layout, kind.shape)));
        }
        if !kind.written_apart_fits() {
            return Err(Refusal::new(
                words::WRITTEN_APART_UNFIT,
                format!(
                    "the pack {pack} declares the kind {} with written_apart {:?},                      which fits only a travelling Table, Entity or Claim (shape {:?}, travel {:?})",
                    kind.name, kind.written_apart, kind.shape, kind.travel
                ),
            ));
        }
        // Need G50: a keeper port admits one pack as the writer of a kind of the core's; no pack sets one.
        if *pack != CORE && kind.keeper_port.is_some() {
            return Err(Refusal::new(words::KEEPER_PORT_CORE_ONLY, format!("the pack {pack} declares the kind {} with a keeper port: only the core's own kinds name one", kind.name)));
        }
    }
    definitions::check(decl, &mut seen)?;
    crate::room_binding::check(decl, &mut seen)?;
    for verb in &decl.verbs {
        if !under_own(&prefixes, &verb.name) {
            return not_own("verb", &verb.name);
        }
        seen.once("verb", &verb.name)?;
        // A pack's verb is guarded by a power of its own (or `setting.key.<K>` for one of its own
        // declared risky Setting keys): a power named by someone else could be held by people whose
        // Grant never showed this pack.
        // TRIAL[pack-12]: the design says only "the power it needs"; built: a pack's verb needs a power under the pack's own name (or its own risky Setting key's power).
        let own_risky_setting_power = verb
            .power
            .as_str()
            .strip_prefix("setting.key.")
            .is_some_and(|key| {
                decl.keys
                    .iter()
                    .any(|k| k.name.as_str() == key && !k.set_by.is_normal())
            });
        if !under_own(&prefixes, &verb.power) && !own_risky_setting_power {
            return not_own("power", &verb.power);
        }
        seen.once_in_list(&verb.name, "effect it reaches", &verb.effects)?;
        let mut losses = Vec::new();
        for l in &verb.losses {
            if losses.contains(l) {
                return Err(seen.twice(&format!("loss {l:?} of the verb {}", verb.name)));
            }
            losses.push(*l);
        }
        match (verb.can_make_money_leave(), &verb.money) {
            (true, None) => {
                return Err(Refusal::new(
                    words::MONEY_WITHOUT_QUOTE,
                    format!("the verb {} can make money leave and says neither how the amount is quoted nor which line pays", verb.name),
                ));
            }
            (false, Some(_)) => {
                return Err(Refusal::new(
                    words::MONEY_WITHOUT_QUOTE,
                    format!("the verb {} quotes an amount but does not say it can make money leave", verb.name),
                ));
            }
            _ => {}
        }
        check_outside(decl, verb)?;
        check_logged(decl, verb)?;
        // DESIGN.md 4.4 and A34: a pack declares itself out of no guarded act. A write that names
        // no effect would meet no guarded row bound to an effect (DESIGN.md 3.7).
        if let Access::Write { .. } = &verb.access {
            if verb.effects.is_empty() {
                return Err(Refusal::new(
                    words::WRITE_WITHOUT_EFFECT,
                    format!("the write {} names no effect it can reach, so no guarded act would be met", verb.name),
                ));
            }
        }
    }
    for effect in &decl.effects {
        if !under_own(&prefixes, &effect.name) {
            return not_own("effect", &effect.name);
        }
        seen.once("effect", &effect.name)?;
    }
    for key in &decl.keys {
        if !under_own(&prefixes, &key.name) {
            return not_own("setting key", &key.name);
        }
        seen.once("setting key", &key.name)?;
        // CHOICE[C21]: a default that refuses work names its carrier (DESIGN.md 3.8 and part 5; Setting's own check).
        key.check()?;
    }
    // A retired key is held to the same rules: its name still takes a value at a place.
    for key in &decl.retired_keys {
        if !under_own(&prefixes, &key.name) {
            return not_own("retired setting key", &key.name);
        }
        seen.once("setting key", &key.name)?;
        key.check()?;
    }
    for value in &decl.values {
        if !under_own(&prefixes, &value.key) {
            return not_own("value for the key", &value.key);
        }
        seen.once("value for the key", &value.key)?;
    }
    for job in &decl.jobs {
        if !under_own(&prefixes, &job.name) {
            return not_own("job", &job.name);
        }
        seen.once("job", &job.name)?;
        job.check()?;
    }
    // The pack tap: an agent the pack brings is named under the pack's own name, once.
    for agent in &decl.agents {
        if !under_own(&prefixes, &agent.name) {
            return not_own("agent", &agent.name);
        }
        seen.once("agent", &agent.name)?;
    }
    // A pack marks its own verbs and kinds and cites its own kinds: a mark or letters said for another's would speak for that owner.
    let mut marks = BTreeSet::new();
    let mut runs_armers_program_seen = false;
    for (verb, mark) in &decl.verb_marks {
        if !under_own(&prefixes, verb) {
            return not_own("mark of the verb", verb);
        }
        if !marks.insert((verb, mark)) {
            return Err(seen.twice(&format!("mark {mark:?} of the verb {verb}")));
        }
        if *mark == core_pack_api::VerbMark::RunsArmersProgram {
            if runs_armers_program_seen {
                return Err(seen.twice("armers program runner verb"));
            }
            runs_armers_program_seen = true;
            if !decl.runs_caller_program.contains(verb) {
                return Err(Refusal::new(
                    words::UNKNOWN_REFERENCE,
                    format!(
                        "the pack {pack} marks {verb} as RunsArmersProgram, which must also be listed in runs_caller_program"
                    ),
                ));
            }
        }
    }
    let mut kind_marks = BTreeSet::new();
    for (kind, mark) in &decl.kind_marks {
        if !under_own(&prefixes, kind) {
            return not_own("mark of the kind", kind);
        }
        if !kind_marks.insert((kind, mark)) {
            return Err(seen.twice(&format!("mark {mark:?} of the kind {kind}")));
        }
        if *mark == core_pack_api::KindMark::ArmersProgramSkill
            && !decl
                .kinds
                .iter()
                .any(|k| k.name == *kind && k.table == core_rows::memory::TABLE_ENTITY)
        {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the pack {pack} marks {kind} as ArmersProgramSkill, which is not a declared entity kind of {pack}"
                ),
            ));
        }
    }
    for (kind, _) in &decl.cited {
        if !under_own(&prefixes, kind) {
            return not_own("citation of the kind", kind);
        }
        seen.once("citation of the kind", kind)?;
    }
    check_settlement(decl)?;
    check_fence_policy(decl)?;
    check_intent_and_brings(decl, &mut seen)?;
    check_file_kinds(decl, &mut seen)?;
    check_hearing(decl)?;
    // The encryption switch, join line C8: a sealed format's purpose is the pack's own, one the pack declares among
    // its purposes, and is named once (two formats of one purpose would state two classes for the same capsules).
    // Whether the class fits the recipient's role is judged at the seal, where the role is known (Secret's).
    for format in &decl.sealed_formats {
        if !under_own(&prefixes, &format.purpose) {
            return not_own("purpose of a sealed format", &format.purpose);
        }
        if !decl.words.purposes.contains(&format.purpose) {
            return Err(Refusal::new(words::UNKNOWN_REFERENCE, format!("the pack {pack} declares a sealed format for the purpose {}, which is not among the purposes it declares", format.purpose)));
        }
        seen.once("sealed format for the purpose", &format.purpose)?;
    }
    for hook in &decl.hooks {
        if !under_own(&prefixes, &hook.name) {
            return not_own("hook", &hook.name);
        }
        seen.once("hook", &hook.name)?;
        check_hook(decl, &prefixes, hook)?;
    }
    for port in &decl.ports_offered {
        if !under_own(&prefixes, &port.name) {
            return not_own("port", &port.name);
        }
        seen.once("port", &port.name)?;
        seen.once_in_list(&port.name, "operation", &port.operations.iter().map(|o| o.name.clone()).collect::<Vec<_>>())?;
    }
    // ARCH-0053: the owner of a form states its shape, once: a second shape under one name would leave each offer that
    // names it with two, and a shape for another owner's form would speak for that owner.
    for form in &decl.forms {
        if !under_own(&prefixes, &form.name) {
            return not_own("form", &form.name);
        }
        seen.once("form", &form.name)?;
    }
    seen.once_in_list(pack, "port it fills", &decl.ports_filled)?;
    seen.once_in_list(pack, "kind it hears", &decl.hears)?;
    for p in &decl.words.purposes {
        if !under_own(&prefixes, p) {
            return not_own("purpose", p);
        }
        seen.once("purpose", p)?;
    }
    // The receipt words and the error words are one sort: words a receipt or a refusal ends in.
    for w in decl.words.receipt_words.iter().chain(&decl.words.error_words) {
        if !word_allowed(decl, &prefixes, w) {
            return not_own("word", w);
        }
        seen.once("word", w)?;
    }
    for ap in &decl.act_powers {
        if !under_own(&prefixes, &ap.verb) {
            return not_own("verb of an act power", &ap.verb);
        }
        if !under_own(&prefixes, &ap.power) {
            return not_own("act power", &ap.power);
        }
        seen.once("act power for verb", &ap.verb)?;
        seen.once("act power", &ap.power)?;
        let Some(verb) = decl.verbs.iter().find(|v| v.name == ap.verb) else {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!("the pack {pack} declares act power {} for verb {}, which it does not declare", ap.power, ap.verb),
            ));
        };
        if verb.callers == Callers::CoreOnly || verb.fills.is_some() {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!("the pack {pack} declares act power {} for core-only or filler verb {}", ap.power, ap.verb),
            ));
        }
        if core_pack_api::act_power_name(ap.verb.as_str()).as_ref() != Some(&ap.power) {
            return Err(Refusal::new(
                words::NOT_UNDER_OWN_NAME,
                format!("the act power {} of {pack} does not match the registered x.power.y form for {}", ap.power, ap.verb),
            ));
        }
        if ap.power == verb.power {
            return Err(Refusal::new(
                words::DECLARED_TWICE,
                format!("the act power {} of {pack} cannot equal the verb's ordinary power", ap.power),
            ));
        }
        if let Some(legacy_key) = core_decls::grant::owner_open_key(ap.verb.as_str())
            && decl.keys.iter().any(|k| k.name == legacy_key)
        {
            return Err(Refusal::new(
                words::DECLARED_TWICE,
                format!("the pack {pack} declares both act power {} and legacy key {legacy_key} for {}", ap.power, ap.verb),
            ));
        }
    }
    for preset in &decl.words.role_presets {
        seen.once("role preset for", &preset.role)?;
        seen.once_in_list(&preset.role, "power of the preset", &preset.powers)?;
        for p in &preset.powers {
            if !under_own(&prefixes, p) {
                return not_own("power of a role preset", p);
            }
            if let Some(ap) = decl.act_powers.iter().find(|ap| &ap.power == p) {
                if preset.role == core_decls::grant::roles::OWNER {
                    return Err(Refusal::new(
                        words::UNKNOWN_REFERENCE,
                        format!("the role preset for {} in {} cannot list act power {p}: Owner holds every power by structure", preset.role, decl.name),
                    ));
                }
                if ap.is_shut() {
                    return Err(Refusal::new(
                        words::UNKNOWN_REFERENCE,
                        format!("the role preset for {} in {} names shut act power {p}", preset.role, decl.name),
                    ));
                }
                continue;
            }
            // A preset joins a power, and a power is what a verb is guarded by: one no verb of the pack declares
            // would join nothing and say nothing.
            if !decl.verbs.iter().any(|verb| &verb.power == p) {
                return Err(Refusal::new(
                    words::UNKNOWN_REFERENCE,
                    format!("the role preset for {} names the power {p}, which no verb of the pack {} is guarded by", preset.role, decl.name),
                ));
            }
        }
    }
    crate::members::validate_member_paths(decl)?;
    for file in &decl.files {
        if !seen.paths.insert(file.path.clone()) {
            return Err(seen.twice(&format!("file {}", file.path)));
        }
    }
    let mut shapes = BTreeSet::new();
    for s in &decl.requests.shapes {
        if !shapes.insert((s.host.to_ascii_lowercase(), s.method.to_ascii_uppercase(), s.path.clone())) {
            return Err(seen.twice(&format!("request shape {} {}{}", s.method, s.host, s.path)));
        }
    }
    // Secret's broker takes the first shape that matches, in the canonical order, which is no order of meaning: two
    // shapes one request can match, of two classes, would class it by their spelling (brief 19, "request-table
    // ambiguity").
    for (i, a) in decl.requests.shapes.iter().enumerate() {
        for b in &decl.requests.shapes[i + 1..] {
            let same_door = a.host.eq_ignore_ascii_case(&b.host) && a.method.eq_ignore_ascii_case(&b.method);
            if same_door && a.class != b.class && paths_overlap(&a.path, &b.path) {
                return Err(Refusal::new(
                    words::REQUEST_AMBIGUOUS,
                    format!("the pack {pack}: one {} request to {} can match both {} and {}, of two classes", a.method, a.host, a.path, b.path),
                ));
            }
        }
    }
    // DESIGN.md 4.1: "A body: the code behind its verbs, jobs and hooks. A pack may have none." Need G22: a job that
    // declares the call it makes is run by the core, so a pack with no body may declare it, and only it.
    if decl.body == BodyForm::None && (!decl.verbs.is_empty() || decl.jobs.iter().any(|j| j.action.is_none()) || !decl.hooks.is_empty()) {
        return Err(Refusal::new(
            words::NOTHING_RUNS_IT,
            format!("the pack {pack} has no body and declares verbs, hooks or jobs without a declared call that nothing would run"),
        ));
    }
    decl.jobs.iter().try_for_each(|job| check_job_call(decl, job))
}

/// Need G22 and the lead's line on an armed job whose verb only the core calls: what a job's firing calls is a verb
/// any caller holding its power may call. The install refuses a job whose own entry (or declared call) is a verb of
/// the pack's own that only the core calls, except the job that hears; a call of another's verb is judged at the
/// firing, where an entry only the core calls is refused `gate.no_such_verb`. Its switch is a Bool key of the pack's
/// own; each source names the pack's own file, NORMAL key of a plain type, or agent. A declared call a person arms
/// (`ArmBy::Power(p)`) declares `under_power(p)` with the same `p`, and `p` is the power of a target of the pack's own.
fn check_job_call(decl: &Declaration, job: &core_decls::schedule::JobDecl) -> Result<(), Refusal> {
    use core_decls::schedule::{ArgSource, JobAction};
    use core_decls::setting::{SetBy, ValueType};
    let bad = |why: String| Err(Refusal::new(words::JOB_CALL, format!("the job {} of {}: {why}", job.name, decl.name)));
    let own_key = |key: &Name| decl.keys.iter().find(|k| &k.name == key);
    if let Some(key) = &job.switch {
        match own_key(key) {
            Some(k) if k.value_type == ValueType::Bool => {}
            _ => return bad(format!("its switch {key} is not a Bool key the pack declares")),
        }
    }
    let target = job.verb_called();
    if !job.hears() {
        if let Some(v) = decl.verbs.iter().find(|v| &v.name == target) {
            if v.callers == Callers::CoreOnly || v.fills.is_some() {
                return bad(format!("it calls {target}, an entry only the core calls; a job calls a verb its power reaches"));
            }
        }
    }
    let Some(JobAction::Call { verb, args }) = &job.action else { return Ok(()) };
    if job.hears() {
        return bad("the job that hears is its pack's own entry and declares no call".into());
    }
    // A firing acts with no more than its armer could: a call a person arms under a power is declared under that
    // same power (`under_power`), and the firing refuses a declared power that is not its target's own; a target of
    // the pack's own is checked here.
    if let core_decls::schedule::ArmBy::Power(arming) = &job.arm_by {
        if job.power.as_ref() != Some(arming) {
            return bad(format!("a person arms its call to {verb} under {arming}, and the job does not declare its call under that power"));
        }
        if let Some(own) = decl.verbs.iter().find(|v| &v.name == verb).filter(|v| &v.power != arming) {
            return bad(format!("a person arms it under {arming}, and its call to {verb} is judged under {}", own.power));
        }
    }
    let prefixes = own_prefixes(decl);
    if verb == &job.name
        || (under_own(&prefixes, verb) && !decl.verbs.iter().any(|v| &v.name == verb))
    {
        return bad(format!("it calls {verb}, which no verb of the pack declares"));
    }
    for arg in args {
        match arg {
            ArgSource::Literal(_)
            | ArgSource::Subject
            | ArgSource::Place
            | ArgSource::FiringRow => {}
            ArgSource::FilePin(path) | ArgSource::FilePinRow { path, .. } => {
                if !decl.files.iter().any(|f| &f.path == path) {
                    return bad(format!(
                        "its call names the file {path}, which the pack does not declare"
                    ));
                }
                if let ArgSource::FilePinRow { table, .. } = arg
                    && !under_own(&prefixes, table)
                {
                    return bad(format!("its call names the table {table} outside the pack"));
                }
            }
            ArgSource::Setting(key) => match own_key(key) {
                Some(k) if k.set_by != SetBy::Normal => return bad(format!("its call reads the risky key {key}")),
                Some(k) if matches!(k.value_type, ValueType::Bool | ValueType::Int | ValueType::Text | ValueType::Name) => {}
                _ => return bad(format!("its call reads {key}, which is not a Bool, Int, Text or Name key the pack declares")),
            },
            ArgSource::FiringMomentPlusSetting(key) | ArgSource::SettingU32(key) => {
                if !own_key(key).is_some_and(|k| {
                    k.set_by == SetBy::Normal && k.value_type == ValueType::Int
                }) {
                    return bad(format!("its call needs a normal Int key of its own, not {key}"));
                }
            }
            ArgSource::Agent(name) => {
                if !decl.agents.iter().any(|a| &a.name == name) {
                    return bad(format!(
                        "its call names the agent {name}, which the pack does not bring"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Resolve only against this declaration. The builder registers these kinds and keys
/// under `decl.name`; a name elsewhere in the build is not enough.
fn check_settlement(decl: &Declaration) -> Result<(), Refusal> {
    use core_rows::store::SettlementBookkeeping::{ConflictOpen, ConflictResolved};
    use core_rows::store::Shape;

    let kind = |name: &Name| decl.kinds.iter().find(|k| &k.name == name);
    let marker = |name: &Name| kind(name).and_then(|k| k.settlement_bookkeeping.as_ref());
    let missing = |name: &Name, role: &str| {
        Refusal::new(
            words::UNKNOWN_REFERENCE,
            format!("the pack {} does not declare {name} as {role} for settlement", decl.name),
        )
    };
    // A marker must be sound even when the pack does not bind settlement verbs.
    for k in &decl.kinds {
        let Some(role) = &k.settlement_bookkeeping else {
            continue;
        };
        if k.shape != Shape::Claim {
            return Err(missing(&k.name, "a claim"));
        }
        if let ConflictResolved { open_kind } = role
            && marker(open_kind) != Some(&ConflictOpen)
        {
            return Err(missing(open_kind, "an open conflict"));
        }
    }
    let Some(s) = &decl.settlement else {
        return Ok(());
    };
    for name in [&s.round, &s.strength, &s.restored] {
        if !kind(name).is_some_and(|k| k.shape == Shape::Table) {
            return Err(missing(name, "a plain table"));
        }
    }
    if marker(&s.conflict_open) != Some(&ConflictOpen) {
        return Err(missing(&s.conflict_open, "an open conflict"));
    }
    if !matches!(marker(&s.conflict_resolved), Some(ConflictResolved { open_kind })
        if open_kind == &s.conflict_open)
    {
        return Err(missing(&s.conflict_resolved, "an answer to the open conflict"));
    }
    for name in [
        &s.access_restricting_predicates,
        &s.conflict_may_lift_restriction,
        &s.archive_quiet_ms,
    ] {
        if !decl.keys.iter().any(|key| &key.name == name) {
            return Err(missing(name, "a setting key"));
        }
    }
    Ok(())
}

/// Resolve only against this declaration. The builder registers the fence policy under
/// `decl.name`; keys must be declared in `decl.keys` and distinct, and taint labels must
/// sit under the pack's own name and be distinct.
fn check_fence_policy(decl: &Declaration) -> Result<(), Refusal> {
    let Some(fp) = &decl.fence_policy else {
        return Ok(());
    };
    let prefixes = own_prefixes(decl);
    let mut seen_keys = BTreeSet::new();
    for key in [
        &fp.foreign_fence,
        &fp.unproven_fence,
        &fp.unproven_fence_payment_keys,
        &fp.network,
    ] {
        if !decl.keys.iter().any(|k| &k.name == key) {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!(
                    "the pack {} does not declare {key} as a setting key for fence_policy",
                    decl.name
                ),
            ));
        }
        if !seen_keys.insert(key) {
            return Err(Refusal::new(
                words::DECLARED_TWICE,
                format!(
                    "the pack {} reuses the setting key {key} in fence_policy",
                    decl.name
                ),
            ));
        }
    }
    for label in [
        &fp.label_fence_unproven,
        &fp.label_foreign_code_reaches_the_engine,
    ] {
        if !under_own(&prefixes, label) {
            return Err(Refusal::new(
                words::NOT_UNDER_OWN_NAME,
                format!(
                    "the pack {} declares fence_policy taint label {label}, not under its own name",
                    decl.name
                ),
            ));
        }
    }
    if fp.label_fence_unproven == fp.label_foreign_code_reaches_the_engine {
        return Err(Refusal::new(
            words::DECLARED_TWICE,
            format!(
                "the pack {} reuses the taint label {} in fence_policy",
                decl.name, fp.label_fence_unproven
            ),
        ));
    }
    Ok(())
}

/// A kind of file the pack keeps (`Declaration::file_kinds`) is made of what this declaration declares: an entity kind,
/// a plain table kind for its versions, three distinct non-empty version fields, and a read that whoever holds its power
/// calls. One kind of file is said once.
fn check_file_kinds(decl: &Declaration, seen: &mut Seen<'_>) -> Result<(), Refusal> {
    let kind = |name: &Name| decl.kinds.iter().find(|kind| kind.name == *name);
    let pack = &decl.name;
    for file in &decl.file_kinds {
        seen.once("kind of file", &file.kind)?;
        let is_entity =
            kind(&file.kind).is_some_and(|kind| kind.table == core_rows::memory::TABLE_ENTITY);
        let is_table = kind(&file.version_kind)
            .is_some_and(|kind| kind.shape == core_rows::store::Shape::Table);
        let is_read = decl.verbs.iter().any(|verb| {
            verb.name == file.read_verb
                && !verb.is_write()
                && verb.callers.is_holders_of_power()
                && verb.fills.is_none()
        });
        let parts = [
            (is_entity, &file.kind, "an entity kind"),
            (is_table, &file.version_kind, "a plain table kind"),
            (is_read, &file.read_verb, "a read for holders of its power"),
        ];
        if let Some((_, name, what)) = parts.into_iter().find(|(is, ..)| !is) {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!("the pack {pack} says {name} of the files it keeps, which is not {what} it declares"),
            ));
        }
        let fields = [&file.number_field, &file.bytes_field, &file.archived_field];
        if fields.iter().any(|field| field.is_empty()) {
            return Err(Refusal::new(
                words::UNKNOWN_REFERENCE,
                format!("the pack {pack} names an empty version field on file kind {}", file.kind),
            ));
        }
        if file.number_field == file.bytes_field
            || file.number_field == file.archived_field
            || file.bytes_field == file.archived_field
        {
            return Err(Refusal::new(
                words::DECLARED_TWICE,
                format!("the pack {pack} reuses a version field name on file kind {}", file.kind),
            ));
        }
    }
    Ok(())
}

/// Need G2: a pack declares at most ONE job that hears, only when it lists a kind it hears, and the verb of that
/// job's name is an entry only the core calls (it fills no port and hears no outcome), so no caller's input reaches
/// it; an entry that writes names the class of an entry only the core calls. A verb of that class is such an entry,
/// whatever it is for (the entry that hears an outcome may name it too).
fn check_hearing(decl: &Declaration) -> Result<(), Refusal> {
    let bad = |why: String| Err(Refusal::new(words::HEARING_ENTRY, format!("the pack {}: {why}", decl.name)));
    if let Some(open) = decl.verbs.iter().find(|v| matches!(&v.access, core_pack_api::Access::Write { class, .. } if *class == core_decls::checkin::classes::STANDING_GRANT_WORK) && v.callers != Callers::CoreOnly) {
        return bad(format!("the verb {} is of the class of an entry only the core calls and may be called by others", open.name));
    }
    check_work(decl)?;
    let mut hearing = decl.jobs.iter().filter(|job| job.hears());
    let Some(job) = hearing.next() else { return Ok(()) };
    if let Some(second) = hearing.next() {
        return bad(format!("the jobs {} and {} both hear; one job is handed every kind the pack hears", job.name, second.name));
    }
    if decl.hears.is_empty() {
        return bad(format!("the job {} hears, and the pack lists no kind it hears", job.name));
    }
    let of_the_class = |v: &crate::declaration::VerbDecl| !matches!(&v.access, core_pack_api::Access::Write { class, .. } if *class != core_decls::checkin::classes::STANDING_GRANT_WORK);
    match decl.verbs.iter().find(|v| v.name == job.name) {
        Some(v) if !of_the_class(v) => bad(format!("the verb {} is the entry that hears and writes: its class is {}", v.name, core_decls::checkin::classes::STANDING_GRANT_WORK)),
        // A change is told with no ask, and a pack's own work goes with no ask only while it is reversible work.
        Some(v) if matches!(&v.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::OneWay, .. }) => bad(format!("the verb {} is the entry that hears and declares itself one-way: a change is told with no ask, which a pack's own work has only while it is reversible work; name the verb that undoes it, or no way back", v.name)),
        Some(v) if v.callers == Callers::CoreOnly && v.fills.is_none() && !decl.verbs.iter().any(|o| o.on_outcome.as_ref() == Some(&v.name)) => Ok(()),
        Some(v) => bad(format!("the verb {} is the entry that hears: it is an entry only the core calls, fills no port and hears no outcome", v.name)),
        None => bad(format!("the job {} hears and no verb of that name is its entry", job.name)),
    }
}

/// A read that is recorded names a kind of this same pack that is a plain table, and only a read is recorded this
/// way (a write leaves its own rows).
fn check_logged(decl: &Declaration, verb: &crate::declaration::VerbDecl) -> Result<(), Refusal> {
    let Some(kind) = &verb.logged_in else { return Ok(()) };
    let bad = |why: String| Err(Refusal::new(words::LOGGED_READ, format!("the verb {}: {why}", verb.name)));
    if verb.is_write() {
        return bad("it is recorded as a read and is a write".into());
    }
    match decl.kinds.iter().find(|k| &k.name == kind) {
        Some(k) if k.shape == core_rows::store::Shape::Table && k.table.is_under(&decl.name) => Ok(()),
        Some(_) => bad(format!("the kind {kind} its calls are recorded in is not a plain table of the pack {}", decl.name)),
        None => bad(format!("the kind {kind} its calls are recorded in is not a kind of the pack {}", decl.name)),
    }
}

/// Need G4: the entry of a declared kind of work is the verb of the kind's name, an entry only the core calls that
/// writes under the class of such an entry, fills no port, hears no outcome and is not the job that hears: no
/// caller's input reaches it. A kind is declared once.
fn check_work(decl: &Declaration) -> Result<(), Refusal> {
    let bad = |why: String| Err(Refusal::new(words::WORK_ENTRY, format!("the pack {}: {why}", decl.name)));
    for (n, work) in decl.work.iter().enumerate() {
        if decl.work[..n].iter().any(|other| other.name == work.name) {
            return Err(Seen::new(&decl.name).twice(&format!("kind of work {}", work.name)));
        }
        let Some(entry) = decl.verbs.iter().find(|v| v.name == work.name) else {
            return bad(format!("the kind of work {} has no entry: no verb of that name", work.name));
        };
        let of_the_class = matches!(&entry.access, core_pack_api::Access::Write { class, .. } if *class == core_decls::checkin::classes::STANDING_GRANT_WORK);
        let only_this = entry.fills.is_none() && !decl.verbs.iter().any(|o| o.on_outcome.as_ref() == Some(&entry.name)) && !decl.jobs.iter().any(|job| job.name == entry.name);
        if entry.callers != Callers::CoreOnly || !of_the_class || !only_this {
            return bad(format!("the verb {} is the entry of a kind of work: it is an entry only the core calls, of the class {}, and is no job, fills no port and hears no outcome", entry.name, core_decls::checkin::classes::STANDING_GRANT_WORK));
        }
    }
    Ok(())
}

/// Card T12: the entry that hears a verb's outcome outside is a verb of this same pack that only the core calls, so
/// no caller can state that a send arrived; a port call to a port of this pack names an operation the port declares.
fn check_outside(decl: &Declaration, verb: &crate::declaration::VerbDecl) -> Result<(), Refusal> {
    let entry = |why: String| Err(Refusal::new(words::OUTCOME_ENTRY, format!("the verb {}: {why}", verb.name)));
    if let Some(hears) = &verb.on_outcome {
        match decl.verbs.iter().find(|v| &v.name == hears) {
            None => return entry(format!("the entry {hears} that hears its outcome is not a verb of the pack {}", decl.name)),
            Some(v) if v.callers != Callers::CoreOnly => {
                return entry(format!("the entry {hears} that hears its outcome may be called by others than the core"));
            }
            Some(_) => {}
        }
    }
    let mut calls = BTreeSet::new();
    for call in &verb.ports {
        if !calls.insert(call) {
            return Err(Seen::new(&decl.name).twice(&format!("port operation {} {} (in {})", call.port, call.operation, verb.name)));
        }
    }
    // Need G1: a verb that fills a port operation is an entry only the core calls, of a port its pack says it
    // fills; one operation has one entry in a pack, the entry hears no outcome, and no line of a declaration names
    // a filler (the caller names it at the call).
    let filler = |why: String| Err(Refusal::new(words::FILLER_ENTRY, format!("the verb {}: {why}", verb.name)));
    if let Some(fills) = &verb.fills {
        if verb.callers != Callers::CoreOnly {
            return filler(format!("it fills the operation {} of the port {} and may be called by others than the core", fills.operation, fills.port));
        }
        if !decl.ports_filled.contains(&fills.port) {
            return filler(format!("it fills an operation of the port {}, which the pack {} does not list among the ports it fills", fills.port, decl.name));
        }
        if decl.verbs.iter().any(|v| v.name != verb.name && v.fills == verb.fills) {
            return Err(Seen::new(&decl.name).twice(&format!("entry that fills {} {}", fills.port, fills.operation)));
        }
        if decl.verbs.iter().any(|v| v.on_outcome.as_ref() == Some(&verb.name)) {
            return filler("it fills a port operation and is also the entry that hears an outcome".into());
        }
    }
    for line in verb.ports.iter().chain(&verb.fills) {
        if let Some(named) = &line.filler {
            return filler(format!("its line {} {} names the filler {named}; a filler is named by the call, never by a declaration", line.port, line.operation));
        }
        if let Some(port) = decl.ports_offered.iter().find(|p| p.name == line.port) {
            crate::build::check_operation(&verb.name, port, &line.operation)?;
            crate::build::check_filled_inside(verb, port)?;
        }
    }
    Ok(())
}

/// Memory's tables for its shapes, where a pack's records, claims, entities and edges live (memory-2; need SI-EDGE).
const MEMORY_SHAPE_TABLES: &[Name] = &[
    core_rows::memory::TABLE_RECORD,
    core_rows::memory::TABLE_CLAIM,
    core_rows::memory::TABLE_ENTITY,
    core_rows::memory::TABLE_EDGE,
];

fn check_hook(decl: &Declaration, prefixes: &[Name], hook: &crate::declaration::HookDecl) -> Result<(), Refusal> {
    let phase = hook.at.phase();
    let bad = |why: String| Err(Refusal::new(words::HOOK_OUTCOME_NOT_ALLOWED, format!("the hook {}: {why}", hook.name)));
    if hook.outcomes.is_empty() {
        return bad("it may return no outcome".into());
    }
    let mut kinds = Vec::new();
    for o in &hook.outcomes {
        if kinds.contains(o) {
            return Err(Seen::new(&decl.name).twice(&format!("outcome {o:?} of the hook {}", hook.name)));
        }
        kinds.push(*o);
        if !o.allowed_in(phase) {
            return bad(format!("{o:?} is not an outcome {phase:?} a verb"));
        }
    }
    // ARCH-0080 section 5: "a host.compact pre-hook may not Skip, because a skipped compaction
    // overflows the next turn".
    if let HookAt::Host { moment: HostMoment::Compact, phase: Phase::Before } = hook.at {
        if hook.outcomes.contains(&OutcomeKind::Skip) {
            return bad("a hook before a compaction may not skip it".into());
        }
    }
    if let HookAt::Before(s) | HookAt::After(s) = &hook.at {
        if s.verbs.is_empty() {
            return bad("it binds to no verb".into());
        }
        // Step 2, D5: a hook before the core's set verb is bound to the pack's OWN keys.
        for key in &s.keys {
            if !under_own(prefixes, key) {
                return Err(Refusal::new(
                    words::NOT_UNDER_OWN_NAME,
                    format!("the hook {} is bound to the key {}, which is not the pack's own", hook.name, key),
                ));
            }
        }
    }
    Ok(())
}

/// True when one path can match both patterns of Secret's request shapes (`*`: one segment; a last `**`: the rest).
fn paths_overlap(a: &str, b: &str) -> bool {
    let seg = |p: &str| p.split('/').filter(|s| !s.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (seg(a), seg(b));
    let mut i = 0;
    loop {
        let rest = |p: &[String]| i + 1 == p.len() && p[i] == "**";
        if (i < a.len() && rest(&a)) || (i < b.len() && rest(&b)) {
            return true;
        }
        match (a.get(i), b.get(i)) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == "*" || y == "*" || x == y => i += 1,
            _ => return false,
        }
    }
}

/// Lineage is a set of pins, not names: two revisions of one pack may be merged.
pub(crate) fn check_lineage(decl: &Declaration) -> Result<(), Refusal> {
    let unfit = |why: &str| Refusal::new(words::LINEAGE_UNFIT, format!("{}: {why}", decl.name));
    if decl.parents.len() > 2 {
        return Err(unfit("a declaration can have at most two parents"));
    }
    if matches!(decl.parents.as_slice(), [a, b] if a == b) {
        return Err(unfit("the same parent pin is listed twice"));
    }
    for parent in &decl.parents {
        if is_reserved(&parent.name) {
            return Err(unfit("a parent cannot have a reserved pack name"));
        }
        if parent.name == decl.name && parent.version == decl.version {
            return Err(unfit("a pack cannot be its own parent at the same version"));
        }
    }
    Ok(())
}

fn check_intent_and_brings(decl: &Declaration, seen: &mut Seen<'_>) -> Result<(), Refusal> {
    const INTENT_MAX: usize = 2_048;
    let pack = &decl.name;
    if let Some(text) = decl.intent() {
        let forbidden = |b: u8| b.is_ascii_control() && !matches!(b, b'\n' | b'\t');
        if text.trim().is_empty() || text.len() > INTENT_MAX || text.bytes().any(forbidden) {
            return Err(Refusal::new(
                words::DECLARATION_UNREADABLE,
                format!(
                    "the intent of {pack} must be nonblank, at most {INTENT_MAX} bytes, \
                     and free of ASCII controls except newline and tab"
                ),
            ));
        }
    }
    for pin in &decl.brings {
        if pin.name == *pack {
            return Err(Refusal::new(
                words::DECLARATION_UNREADABLE,
                format!("the pack {pack} cannot bring itself"),
            ));
        }
        if is_reserved(&pin.name) {
            return Err(Refusal::new(
                words::RESERVED_NAME,
                format!("the pack {pack} cannot bring the reserved name {}", pin.name),
            ));
        }
        seen.once("brought pack", &pin.name)?;
    }
    Ok(())
}

/// Names seen inside one declaration, by sort.
pub(crate) struct Seen<'a> {
    pack: &'a Name,
    names: BTreeSet<(String, Name)>,
    paths: BTreeSet<String>,
}

impl<'a> Seen<'a> {
    fn new(pack: &'a Name) -> Seen<'a> {
        Seen { pack, names: BTreeSet::new(), paths: BTreeSet::new() }
    }
    pub(crate) fn twice(&self, what: &str) -> Refusal {
        Refusal::new(words::DECLARED_TWICE, format!("the pack {} declares the {what} twice", self.pack))
    }
    pub(crate) fn once(&mut self, sort: &str, name: &Name) -> Result<(), Refusal> {
        if self.names.insert((sort.to_string(), name.clone())) { Ok(()) } else { Err(self.twice(&format!("{sort} {name}"))) }
    }
    fn once_in_list(&self, of: &Name, sort: &str, list: &[Name]) -> Result<(), Refusal> {
        let mut seen = BTreeSet::new();
        for n in list {
            if !seen.insert(n) {
                return Err(self.twice(&format!("{sort} {n} (in {of})")));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod written_apart_tests {
    use super::validate;
    use crate::words;
    use core_base::register::Name;
    use core_pack_api::{Declaration, Version};
    use core_rows::store::{KindDecl, Shape};

    fn with(kind: KindDecl) -> Declaration {
        let mut d = Declaration::new(Name::new("notes"), Version::new(1, 0, 0));
        d.kinds = vec![kind];
        d
    }

    #[test]
    fn refuses_both_stand_on_record_or_non_travelling_kind() {
        let rec = KindDecl::new(
            Name::new("notes.rec"),
            Name::new("notes.rec"),
            Shape::Record,
        )
        .both_stand();
        assert_eq!(validate(&with(rec)).unwrap_err().word, words::WRITTEN_APART_UNFIT);

        let local = KindDecl::new(
            Name::new("notes.local"),
            Name::new("notes.local"),
            Shape::Table,
        )
        .stays_on_one_machine("only here")
        .both_stand();
        assert_eq!(validate(&with(local)).unwrap_err().word, words::WRITTEN_APART_UNFIT);

        let ok_table = KindDecl::new(
            Name::new("notes.tbl"),
            Name::new("notes.tbl"),
            Shape::Table,
        )
        .both_stand();
        assert!(validate(&with(ok_table)).is_ok());
        let ok_entity = KindDecl::new(
            Name::new("notes.ent"),
            core_rows::memory::TABLE_ENTITY,
            Shape::Entity { document: None },
        )
        .both_stand();
        assert!(validate(&with(ok_entity)).is_ok());
        let ok_claim = KindDecl::new(
            Name::new("notes.clm"),
            core_rows::memory::TABLE_CLAIM,
            Shape::Claim,
        )
        .both_stand();
        assert!(validate(&with(ok_claim)).is_ok());
    }
}
