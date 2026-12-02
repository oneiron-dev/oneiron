//! The declaration and the pure parts, run alone (`cargo test -p pack-egress-policy --lib`): the verdict's rules as
//! properties (strictest stands, first written of equals, none loosens as FIX 10033's kin, not judged is never passed, FIX 8774
//! every entry is read), the reader's refusals (old `compile_pattern_rules`), and what the hook answers.

use crate::body::{in_force, outcome_of};
use crate::forms::{Action, Tier};
use crate::rules::{self, Bounds, Pattern, Role, Rule, WhenNotJudged};
use crate::verdict::{Judgement, judge};
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::{ActContext, CompiledBody, HookAt, HookOutcome, HookPoint, Phase, SettingsInForce, check_outcomes};
use proptest::prelude::*;

const BOUNDS: Bounds = Bounds { name_max_bytes: 64, pattern_max_bytes: 512 };

fn entry(fields: &[(&str, &str)]) -> Value {
    Value::Map(fields.iter().map(|(k, v)| (k.to_string(), Value::Text(v.to_string()))).collect())
}

fn read_one(rules: Vec<Value>, patterns: Vec<Value>) -> Result<(Vec<Rule>, Vec<Pattern>), core_pack_api::base::register::Refusal> {
    rules::read(Some(&Value::List(rules)), Some(&Value::List(patterns)), BOUNDS)
}

fn action(n: u8) -> Action {
    match n % 5 {
        0 => Action::Warn,
        1 => Action::WriteAgain,
        2 => Action::RouteToHelp(Tier::Concern),
        3 => Action::Stop,
        _ => Action::Hold,
    }
}

fn pattern(name: &str, expression: &str, action: Action, role: Role) -> Pattern {
    Pattern { name: name.into(), expression: regex::Regex::new(expression).unwrap(), action, role }
}

fn rule(name: &str, when_not_judged: WhenNotJudged) -> Rule {
    Rule { name: name.into(), rule: "no secret leaves".into(), action: Action::Stop, person: None, when_not_judged, why: None }
}

fn strictness(j: &Judgement) -> u8 {
    j.standing.as_ref().map_or(0, |(a, _)| a.strictness())
}

fn id(text: &str) -> Id {
    Id::of(Purpose::new("egress.test"), &[text.as_bytes()])
}

fn cx(settings: SettingsInForce) -> ActContext {
    let actor = Holder { kind: HolderKind::Person, id: id("ann") };
    let place = Place { world: id("world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id("p")) };
    ActContext { actor, for_whom: actor, place, settings, at: Moment(1), act: id("act"), scope: ScopeValue::nothing(actor.id, Moment(1)) }
}

/// A view that gives no row: the hook reads none.
struct NoRows;

impl core_pack_api::rows::store::View for NoRows {
    fn get(&self, _: &core_pack_api::rows::store::RowKey) -> Option<core_pack_api::rows::store::Row> {
        None
    }
    fn scan(&self, _: &core_pack_api::base::register::Name, _: &[u8]) -> Vec<(Vec<u8>, core_pack_api::rows::store::Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

fn defaults() -> SettingsInForce {
    declaration().keys.into_iter().map(|k| (k.name, k.default)).collect()
}

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn the_four_keys_of_the_guard_are_risky_and_the_bounds_are_normal() {
    for key in declaration().keys {
        let risky = [keys::ON, keys::RULES, keys::PATTERNS, keys::REACH].contains(&key.name);
        assert_eq!(key.set_by == SetBy::Risky, risky, "{}", key.name);
    }
}

#[test]
fn the_hook_stands_before_the_two_sends_alone_and_may_stop_them() {
    let d = declaration();
    let [hook] = d.hooks.as_slice() else { panic!("one hook") };
    let HookAt::Before(selector) = &hook.at else { panic!("before the verb") };
    for (verb, _) in SENDS_JUDGED {
        assert!(selector.verbs.iter().any(|p| p.matches(verb)), "{verb}");
    }
    let others = [Name::new("mail.message.find"), Name::new("mail.draft.put"), Name::new("channels.cancel"), Name::new("mail.message.sender")];
    assert!(others.iter().all(|v| selector.verbs.iter().all(|p| !p.matches(v))), "as narrow as its work");
    assert!(hook.outcomes.contains(&core_pack_api::OutcomeKind::Skip), "a declared blocking hook");
    let asked: Vec<_> = d.grant_asked.powers.iter().cloned().collect();
    assert_eq!(asked.len(), SENDS_JUDGED.len());
}

#[test]
fn switched_off_or_with_no_rule_nothing_runs() {
    let p = [pattern("p", "x", Action::Stop, Role::Decide)];
    let r = [rule("r", WhenNotJudged::Hold)];
    let off = judge(false, &r, &p, Some("x"));
    assert_eq!((off.word.clone(), off.matched.len(), off.not_judged.len(), off.delivers()), (words::PASSED, 0, 0, true));
    let empty = judge(true, &[], &[], Some("x"));
    assert_eq!((empty.word.clone(), empty.delivers()), (words::PASSED, true));
}

#[test]
fn a_log_pattern_is_recorded_and_gates_nothing_and_an_escalated_hit_is_not_judged() {
    let j = judge(true, &[], &[pattern("seen", "x", Action::Stop, Role::Log)], Some("x"));
    assert_eq!((j.word.clone(), j.matched.clone(), j.delivers()), (words::PASSED, vec!["seen".to_string()], true));
    let j = judge(true, &[], &[pattern("ask", "x", Action::Stop, Role::Escalate)], Some("x"));
    assert_eq!((j.word.clone(), j.not_judged.clone(), j.delivers()), (words::NOT_JUDGED, vec!["ask".to_string()], true));
}

#[test]
fn a_text_not_handed_matches_no_pattern_and_judges_nothing() {
    let p = [pattern("p", ".*", Action::Stop, Role::Decide), pattern("l", ".*", Action::Stop, Role::Log)];
    let j = judge(true, &[], &p, None);
    assert!(j.matched.is_empty());
    assert_eq!((j.word.clone(), j.not_judged.clone(), j.delivers()), (words::NOT_JUDGED, vec!["p".to_string()], true));
}

#[test]
fn a_rule_that_says_hold_when_not_judged_holds_and_reads_not_judged() {
    let j = judge(true, &[rule("r", WhenNotJudged::Hold)], &[], Some("x"));
    assert_eq!((j.word.clone(), j.delivers(), j.standing.map(|(_, n)| n)), (words::NOT_JUDGED, false, Some("r".to_string())));
}

#[test]
fn a_decided_hold_spares_the_scorer_and_a_weaker_decision_does_not() {
    let r = [rule("r", WhenNotJudged::Hold)];
    let hold = judge(true, &r, &[pattern("p", "x", Action::Hold, Role::Decide)], Some("x"));
    assert_eq!((hold.word.clone(), hold.not_judged.len()), (words::HELD, 0));
    let warn = judge(true, &r, &[pattern("p", "x", Action::Warn, Role::Decide)], Some("x"));
    assert_eq!((warn.word.clone(), warn.delivers(), warn.not_judged.clone()), (words::NOT_JUDGED, false, vec!["r".to_string()]));
}

proptest! {
    /// Of several that fire the strictest stands; of equals the one written first (old `decision_severity`, and
    /// "rule order breaks ties").
    #[test]
    fn the_strictest_stands_and_the_first_written_of_equals(actions in proptest::collection::vec(0u8..5, 1..12)) {
        let p: Vec<Pattern> = actions.iter().enumerate().map(|(i, a)| pattern(&format!("p{i}"), "x", action(*a), Role::Decide)).collect();
        let j = judge(true, &[], &p, Some("x"));
        let top = actions.iter().map(|a| action(*a).strictness()).max().unwrap();
        let first = actions.iter().position(|a| action(*a).strictness() == top).unwrap();
        prop_assert_eq!(j.standing.clone().map(|(_, n)| n), Some(format!("p{first}")));
        prop_assert_eq!(j.delivers(), top == 1);
        prop_assert_eq!(j.word, action(actions[first]).word());
    }

    /// FIX 10033's kin (the old fix: an ordinary hold or block is never turned into an allow while the policy moves):
    /// no entry added to the rules in force makes the verdict less strict, or makes a verdict that did not deliver
    /// deliver.
    #[test]
    fn no_entry_added_beside_the_others_loosens_the_verdict(
        base in proptest::collection::vec((0u8..5, 0u8..3, any::<bool>()), 0..6),
        holds in proptest::collection::vec(any::<bool>(), 0..3),
        extra in (0u8..5, 0u8..3, any::<bool>(), any::<bool>()),
    ) {
        let role = |r: u8| [Role::Decide, Role::Escalate, Role::Log][r as usize];
        let expr = |m: bool| if m { "x" } else { "y" };
        let p: Vec<Pattern> = base.iter().enumerate().map(|(i, (a, r, m))| pattern(&format!("p{i}"), expr(*m), action(*a), role(*r))).collect();
        let r: Vec<Rule> = holds.iter().enumerate().map(|(i, h)| rule(&format!("r{i}"), if *h { WhenNotJudged::Hold } else { WhenNotJudged::Deliver })).collect();
        let before = judge(true, &r, &p, Some("x"));
        let (mut p2, mut r2) = (p.clone(), r.clone());
        if extra.3 {
            p2.push(pattern("extra", expr(extra.2), action(extra.0), role(extra.1)));
        } else {
            r2.push(rule("extra", if extra.2 { WhenNotJudged::Hold } else { WhenNotJudged::Deliver }));
        }
        let after = judge(true, &r2, &p2, Some("x"));
        prop_assert!(strictness(&after) >= strictness(&before));
        prop_assert!(before.delivers() || !after.delivers());
        // A rule in force that could not be judged never reads as passed.
        if !r2.is_empty() && strictness(&after) < 5 {
            prop_assert_ne!(after.word, words::PASSED);
        }
    }

    /// FIX 8774: a set is never refused, shortened or truncated for how many entries it carries.
    #[test]
    fn every_entry_is_read_however_many(n in 0usize..300) {
        let rules: Vec<Value> = (0..n).map(|i| entry(&[("name", &format!("r{i}")), ("rule", "no secret leaves"), ("action", "stop")])).collect();
        let (read, _) = read_one(rules, Vec::new()).unwrap();
        prop_assert_eq!(read.len(), n);
    }
}

#[test]
fn an_entry_that_does_not_read_is_refused_and_the_refusal_names_its_key() {
    let ok_rule = |extra: &[(&str, &str)]| {
        let mut f = vec![("name", "r"), ("rule", "no secret leaves"), ("action", "stop")];
        f.extend_from_slice(extra);
        f.dedup_by_key(|(k, _)| *k);
        entry(&f)
    };
    let long_name = "n".repeat(65);
    let long_expression = "a".repeat(513);
    let bad_rules = [
        entry(&[("name", " "), ("rule", "r"), ("action", "stop")]),
        entry(&[("name", &long_name), ("rule", "r"), ("action", "stop")]),
        entry(&[("name", "two words"), ("rule", "r"), ("action", "stop")]),
        entry(&[("name", "r"), ("rule", ""), ("action", "stop")]),
        entry(&[("name", "r"), ("rule", "r"), ("action", "shout")]),
        entry(&[("name", "r"), ("rule", "r"), ("action", "stop"), ("tier", "concern")]),
        entry(&[("name", "r"), ("rule", "r"), ("action", "route_to_help"), ("tier", "soon")]),
        entry(&[("name", "r"), ("rule", "r"), ("action", "stop"), ("when_not_judged", "maybe")]),
        entry(&[("name", "r"), ("rule", "r"), ("action", "stop"), ("colour", "red")]),
        Value::Text("egress.unreadable".into()),
    ];
    for bad in bad_rules {
        let refusal = read_one(vec![bad.clone()], Vec::new()).unwrap_err();
        assert_eq!(refusal.word, words::RULE_UNREADABLE, "{bad:?}");
        assert!(refusal.why.contains(keys::RULES.as_str()), "{refusal:?}");
    }
    let bad_patterns = [
        entry(&[("name", "p"), ("expression", ""), ("action", "stop")]),
        entry(&[("name", "p"), ("expression", &long_expression), ("action", "stop")]),
        entry(&[("name", "p"), ("expression", "("), ("action", "stop")]),
        entry(&[("name", "p"), ("expression", "x"), ("action", "stop"), ("role", "shout")]),
    ];
    for bad in bad_patterns {
        let refusal = read_one(Vec::new(), vec![bad.clone()]).unwrap_err();
        assert_eq!(refusal.word, words::RULE_UNREADABLE, "{bad:?}");
        assert!(refusal.why.contains(keys::PATTERNS.as_str()), "{refusal:?}");
    }
    // One name across both lists: a verdict could not tell the two apart.
    let refusal = read_one(vec![ok_rule(&[])], vec![entry(&[("name", "r"), ("expression", "x"), ("action", "stop")])]).unwrap_err();
    assert!(refusal.why.contains("repeats a name"), "{refusal:?}");
    // The value an unreadable row reads as (the key's strictest) refuses too: nothing leaves on rules not read.
    let strictest = declaration().keys.into_iter().find(|k| k.name == keys::RULES).unwrap().strictest;
    assert_eq!(rules::read(Some(&strictest), None, BOUNDS).unwrap_err().word, words::RULE_UNREADABLE);
    // A well-formed rule reads, with its defaults.
    let (read, _) = read_one(vec![ok_rule(&[("tier", "imminent"), ("action", "route_to_help")])], Vec::new()).unwrap();
    assert_eq!(read[0].when_not_judged, WhenNotJudged::Deliver);
}

#[test]
fn the_hook_answers_a_stop_with_a_skip_a_hold_with_an_ask_and_a_warning_with_a_note() {
    let d = declaration();
    let hook = &d.hooks[0];
    let on = |a: Action| judge(true, &[], &[pattern("the-rule", "x", a, Role::Decide)], Some("x"));
    for (a, expected) in [(Action::Stop, "skip"), (Action::WriteAgain, "skip"), (Action::RouteToHelp(Tier::Concern), "skip"), (Action::Hold, "ask"), (Action::Warn, "note")] {
        let outcomes = outcome_of(&on(a));
        check_outcomes(hook, &outcomes).expect("declared");
        let (kind, line) = match &outcomes[..] {
            [HookOutcome::Skip { reason }] => ("skip", reason.clone()),
            [HookOutcome::Ask { question }] => ("ask", question.clone()),
            [HookOutcome::AddNote(note)] => ("note", note.clone()),
            other => panic!("{other:?}"),
        };
        assert_eq!(kind, expected, "{a:?}");
        assert!(line.contains("the-rule") && line.contains(a.word().as_str()), "{line}");
    }
    assert_eq!(outcome_of(&judge(true, &[], &[], Some("x"))), vec![HookOutcome::Continue]);
}

#[test]
fn the_hook_handed_no_key_of_its_own_says_not_judged_and_the_send_goes_on() {
    let point = HookPoint { verb: SENDS_JUDGED[0].0.clone(), phase: Phase::Before, args: Vec::new(), result: None };
    let view = NoRows;
    let outcomes = body().hook(&hooks::BEFORE_SEND, &cx(SettingsInForce::new()), &view, &point).unwrap();
    let [HookOutcome::AddNote(note)] = &outcomes[..] else { panic!("{outcomes:?}") };
    assert!(note.starts_with(words::NOT_JUDGED.as_str()), "{note}");
    // Handed its keys (when the core hands them), a hold rule holds the send though its text is not handed (G33).
    let mut settings = defaults();
    settings.insert(keys::RULES, Value::List(vec![entry(&[("name", "r"), ("rule", "no secret"), ("action", "stop"), ("when_not_judged", "hold")])]));
    let outcomes = body().hook(&hooks::BEFORE_SEND, &cx(settings.clone()), &view, &point).unwrap();
    assert!(matches!(&outcomes[..], [HookOutcome::Ask { .. }]), "{outcomes:?}");
    // An empty reach is the guard switched off.
    settings.insert(keys::REACH, Value::List(Vec::new()));
    assert_eq!(body().hook(&hooks::BEFORE_SEND, &cx(settings), &view, &point).unwrap(), vec![HookOutcome::Continue]);
    assert!(in_force(&SettingsInForce::new()).unwrap().is_none());
}

/// A stand-in of the core that answers no call: a refusal that comes before any call of the core needs no other.
struct NoCore;

impl core_pack_api::CoreCalls for NoCore {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> core_pack_api::InnerCall {
        panic!("no core in this test answers {verb}")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, core_pack_api::base::register::Refusal> {
        panic!("no core in this test stages bytes")
    }
    fn read_blob(&self, _: &dyn core_pack_api::rows::store::View, _: &core_pack_api::rows::store::RowKey, _: &core_pack_api::rows::store::BlobHash, _: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, core_pack_api::base::register::Refusal> {
        panic!("no core in this test reads bytes")
    }
    fn call_port(&self, call: &core_pack_api::PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        panic!("no core in this test answers {}", call.port)
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        panic!("no core in this test holds Memory")
    }
}

#[test]
fn the_verb_handed_no_key_of_its_own_is_refused_and_never_reads_as_no_rule() {
    let args = postcard::to_allocvec(&crate::forms::JudgeArgs { text: "until Sunday at the weir".into(), about: None }).expect("the arguments encode");
    let input = postcard::to_allocvec(&core_pack_api::ActInput { args, ..Default::default() }).expect("the frame encodes");
    let refusal = body().call(&verbs::JUDGE, &cx(SettingsInForce::new()), &NoRows, &input, &NoCore).expect_err("an act handed no key is refused");
    assert_eq!(refusal.word, words::RULES_NOT_HANDED);
    assert!(refusal.why.contains(keys::RULES.as_str()) && refusal.why.contains(keys::PATTERNS.as_str()), "the refusal names the keys: {refusal:?}");
    // The same act handed the pack's keys with no rule in them is judged, and passes.
    let answer = body().call(&verbs::JUDGE, &cx(defaults()), &NoRows, &input, &NoCore).expect("the act is judged");
    let verdict: crate::forms::Verdict = postcard::from_bytes(&answer.output).expect("the verdict reads");
    assert_eq!(verdict.word, words::PASSED);
}
