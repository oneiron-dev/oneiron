//! The body: the verb `egress.judge` and the hook `egress.before_send`. Both read the rules in force from the act's
//! Settings and hand them to the pure verdict ([`crate::verdict::judge`]).

use crate::declaration::declaration;
use crate::forms::{Action, HelpReadArgs, HelpRow, JudgeArgs, Verdict};
use crate::rules::{self, Bounds, Pattern, Rule};
use crate::verdict::{self, Judgement, TEXT_CEILING_BYTES};
use crate::{PACK, SENDS_JUDGED, hooks, keys, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Phase, Pin, SettingsInForce, read_input};

/// The compiled body. It holds its own declaration: the help kind and the judge's input frame are read from it.
#[derive(Clone, Debug)]
pub struct EgressBody {
    declaration: Declaration,
    pin: Pin,
}

/// The body a host compiles in.
pub fn body() -> EgressBody {
    let declaration = declaration();
    let pin = declaration.pin();
    EgressBody { declaration, pin }
}

fn no_such_entry(what: impl std::fmt::Display) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no entry for {what}"))
}

/// The cap `key` holds in this act: none while nobody has set it. A value that is no count lets no entry through.
fn cap(settings: &SettingsInForce, key: &Name) -> usize {
    match settings.get(key) {
        None | Some(Value::Absent) => usize::MAX,
        Some(value) => value
            .as_int()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0),
    }
}

/// The guard as it stands in this act's Settings: on, the rules, the patterns. An act handed none of this pack's keys,
/// or `egress.on` without both lists, read no rule: it is refused (`egress.rules_not_handed`, naming `entry`), never
/// judged as if no rule were in force.
pub fn in_force(settings: &SettingsInForce, entry: &Name) -> Result<(bool, Vec<Rule>, Vec<Pattern>), Refusal> {
    let not_handed = || Refusal::new(words::RULES_NOT_HANDED, format!("the act of {entry} was handed no key of {PACK}: no rule was read; the keys are {} and {}", keys::RULES, keys::PATTERNS));
    let on = settings.get(&keys::ON).ok_or_else(not_handed)?;
    if settings.get(&keys::RULES).is_none() || settings.get(&keys::PATTERNS).is_none() {
        return Err(not_handed());
    }
    let on = !matches!(on, Value::Bool(false));
    let bounds = Bounds {
        name_max_bytes: cap(settings, &keys::NAME_MAX_BYTES),
        pattern_max_bytes: cap(settings, &keys::PATTERN_MAX_BYTES),
    };
    if !on {
        return Ok((false, Vec::new(), Vec::new()));
    }
    let (rules, patterns) = rules::read(settings.get(&keys::RULES), settings.get(&keys::PATTERNS), bounds)?;
    Ok((true, rules, patterns))
}

/// The key an entry of the guard is written in: names are one across both lists ([`rules::read`]).
fn key_of(name: &str, patterns: &[Pattern]) -> Name {
    if patterns.iter().any(|p| p.name == name) { keys::PATTERNS } else { keys::RULES }
}

/// The line a note or a skip carries: the word, the entry that stands and its key, the entries not judged. No text of
/// the act.
fn line_of(j: &Judgement, patterns: &[Pattern]) -> String {
    let mut line = j.word.to_string();
    if let Some((_, name)) = &j.standing {
        let key = key_of(name, patterns);
        let what = if key == keys::PATTERNS { "pattern" } else { "rule" };
        line.push_str(&format!(": the {what} `{name}` of {key}"));
        if j.word == words::NOT_JUDGED {
            line.push_str(", which could not be judged: the words of this send are not handed to the pack");
        }
    }
    if !j.not_judged.is_empty() {
        line.push_str(&format!("; not judged: {}", j.not_judged.join(", ")));
    }
    line
}

/// What the hook answers for a judgement: a delivery goes on (with a note that names what was not judged), every end
/// that does not deliver skips the send with the entry's name and the key that would let it through. A hold skips too:
/// a hook's ask is not built (G68), and an ask would end in a refusal that names no rule.
pub fn outcome_of(j: &Judgement, patterns: &[Pattern]) -> Vec<HookOutcome> {
    match &j.standing {
        Some((action, name)) if !action.delivers() => {
            vec![HookOutcome::Skip { reason: format!("{}; the Owner may change it with {}", line_of(j, patterns), key_of(name, patterns)) }]
        }
        _ if j.word == words::PASSED => vec![HookOutcome::Continue],
        _ => vec![HookOutcome::AddNote(line_of(j, patterns))],
    }
}

impl EgressBody {
    fn judge(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| v.name == verbs::JUDGE).ok_or_else(|| no_such_entry(verbs::JUDGE))?;
        let frame = read_input(decl, &cx.place, input)?;
        let args: JudgeArgs = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, format!("the arguments of {} do not read as its input form", verbs::JUDGE)))?;
        if args.text.len() > TEXT_CEILING_BYTES {
            return Err(Refusal::new(words::TEXT_TOO_LONG, format!("the text has {} bytes; the pack reads at most {TEXT_CEILING_BYTES}", args.text.len())));
        }
        let (on, rules, patterns) = in_force(&cx.settings, &verbs::JUDGE)?;
        let j = verdict::judge(on, &rules, &patterns, Some(&args.text));
        let mut batch = Batch::new();
        let mut help = None;
        if let Some((Action::RouteToHelp(tier), rule)) = &j.standing {
            // The row of `egress.help` hangs on the judged row, so that its erase takes it (sentence 7).
            let source = args.about.as_ref().ok_or_else(|| {
                Refusal::new(words::SOURCE_REQUIRED, format!("the rule `{rule}` routes to help, and a route to help needs the row the text comes from (`about`) so that its row goes with that row's erase"))
            })?;
            // The person concerned is the one the act is for, and only a person (or an agent) is one.
            if cx.for_whom.kind != HolderKind::Person {
                return Err(Refusal::new(words::NO_PERSON_CONCERNED, format!("the rule `{rule}` routes to help, and the act is for a {:?}, not a person: a help row names a person concerned", cx.for_whom.kind)));
            }
            let row = HelpRow { act: cx.act, rule: rule.clone(), tier: *tier, person: cx.for_whom.id };
            let key = RowKey::by_id(kinds::HELP, cx.act);
            let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::HELP).ok_or_else(|| no_such_entry(kinds::HELP))?;
            let draft = Draft::in_form(key.clone(), kinds::HELP, cx.place, &row)
                .map_err(|_| Refusal::new(words::NO_SUCH_ENTRY, "the help row does not write in its stored form"))?;
            let class = if cx.actor.kind == HolderKind::Person { WriterClass::Human } else { WriterClass::Agent };
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at };
            batch = core.memory().put_table_row(view, kind, &writer, draft, std::slice::from_ref(source))?;
            help = Some(key);
        }
        let verdict = Verdict {
            word: j.word.clone(),
            rule: j.standing.as_ref().map(|(_, r)| r.clone()),
            deliver: j.delivers(),
            matched: j.matched,
            not_judged: j.not_judged,
            help,
        };
        let output = postcard::to_allocvec(&verdict).map_err(|_| no_such_entry("the verdict's form"))?;
        // The receipt ends in the verdict's word (sentence 5: a rule not judged ends in `egress.not_judged`).
        Ok(Answer { output, batch, ..Answer::default() }.ending_in(verdict.word))
    }

    /// The rows of `egress.help` asked for, as stored, that the act's view gives at or inside the call's place; a row out
    /// of reach is answered as not there.
    fn help_read(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| v.name == verbs::HELP_READ).ok_or_else(|| no_such_entry(verbs::HELP_READ))?;
        let frame = read_input(decl, &cx.place, input)?;
        let args: HelpReadArgs = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, format!("the arguments of {} do not read as its input form", verbs::HELP_READ)))?;
        let asked = if args.key.table == kinds::HELP { vec![args.key] } else { core.memory().rows_written_from(view, &args.key) };
        let rows: Vec<HelpRow> = asked
            .iter()
            .filter(|key| key.table == kinds::HELP)
            .filter_map(|key| view.get(key))
            .filter(|row| row.place.is_inside(&cx.place))
            .filter_map(|row| row.read_in_form::<HelpRow>().ok())
            .collect();
        let output = postcard::to_allocvec(&rows).map_err(|_| no_such_entry("the help rows' form"))?;
        Ok(Answer { output, ..Answer::default() })
    }

    fn before_send(&self, cx: &ActContext, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        // The declaration names each send exactly (`Exact`), so the core asks this hook for those verbs alone.
        let Some((_, class)) = SENDS_JUDGED.iter().find(|(verb, _)| point.verb.is_under(verb)) else { return Err(no_such_entry(&point.verb)) };
        if point.phase != Phase::Before {
            return Err(no_such_entry(format!("{} after {}", hooks::BEFORE_SEND, point.verb)));
        }
        // `egress.on` and `egress.reach` first: a send the guard is off for or does not reach compiles no pattern and is
        // refused for no entry. Handed no `egress.on`, the act read no rule: `in_force` refuses it, and a blocking
        // hook's refusal stops the act.
        let on = cx.settings.get(&keys::ON);
        let reached = matches!(cx.settings.get(&keys::REACH), Some(Value::List(reach)) if reach.contains(&Value::Name(class.clone())));
        if on.is_some() && (matches!(on, Some(Value::Bool(false))) || !reached) {
            return Ok(vec![HookOutcome::Continue]);
        }
        let (on, rules, patterns) = in_force(&cx.settings, &hooks::BEFORE_SEND)?;
        // NEED G33: the hook is not handed the content the verb will show (`mail.message.send` carries ids): a `decide`
        // pattern that does not deliver refuses the send, every rule goes by its own `when_not_judged`.
        Ok(outcome_of(&verdict::judge(on, &rules, &patterns, None), &patterns))
    }
}

impl CompiledBody for EgressBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::JUDGE => self.judge(cx, view, input, core),
            n if n == &verbs::HELP_READ => self.help_read(cx, view, input, core),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook == &hooks::BEFORE_SEND { self.before_send(cx, point) } else { Err(no_such_entry(hook)) }
    }
}
