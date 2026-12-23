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
use core_pack_api::decls::setting::{Value};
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
    assert!(!hook.outcomes.contains(&core_pack_api::OutcomeKind::Ask), "no ask until G68: a hold is a skip");
    // The power to run before each send, and nothing else: no power of the sends themselves.
    let asked: Vec<Name> = d.grant_asked.powers.iter().cloned().collect();
    let mut expected: Vec<Name> = SENDS_JUDGED.iter().map(|(verb, _)| core_pack_api::run_before(verb)).collect();
    expected.sort();
    assert_eq!(asked, expected);
}

#[test]
fn a_text_not_handed_matches_no_pattern_and_a_decided_pattern_it_cannot_read_delivers_only_when_it_warns() {
    // TURNED ROUND by the lead's ruling on G33 and the chief's ruling A: a `decide` pattern that writes again, routes to
    // help, stops or holds, put in force by the Owner, fails closed where the words are not handed; a decided warning, an
    // escalated pattern and a rule that delivers when not judged go with a note; a `log` pattern does nothing.
    for a in [Action::WriteAgain, Action::RouteToHelp(Tier::Concern), Action::Stop, Action::Hold] {
        let p = [pattern("p", ".*", a, Role::Decide), pattern("l", ".*", Action::Stop, Role::Log)];
        let j = judge(true, &[], &p, None);
        assert!(j.matched.is_empty());
        assert_eq!((j.word.clone(), j.not_judged.clone(), j.delivers()), (words::NOT_JUDGED, vec!["p".to_string()], false), "{a:?}");
        assert_eq!(j.standing.map(|(_, n)| n), Some("p".to_string()));
    }
    let p = [pattern("w", ".*", Action::Warn, Role::Decide), pattern("e", ".*", Action::Stop, Role::Escalate), pattern("l", ".*", Action::Stop, Role::Log)];
    let j = judge(true, &[rule("r", WhenNotJudged::Deliver)], &p, None);
    assert_eq!((j.word.clone(), j.not_judged.clone(), j.delivers()), (words::NOT_JUDGED, vec!["w".to_string(), "e".to_string(), "r".to_string()], true));
}

#[test]
fn a_decide_hit_is_the_verdict_and_no_rule_goes_to_the_scorer_so_a_decided_stop_stays_a_stop() {
    // Old classify.rs (`owner_pattern_only_pass`): the scorer is asked only when the acting role is not `decide`.
    let r = [rule("r", WhenNotJudged::Hold)];
    let stop = judge(true, &r, &[pattern("p", "x", Action::Stop, Role::Decide)], Some("x"));
    assert_eq!((stop.word.clone(), stop.standing.clone().map(|(a, n)| (a, n)), stop.not_judged.len()), (words::STOPPED, Some((Action::Stop, "p".to_string())), 0));
    let hold = judge(true, &r, &[pattern("p", "x", Action::Hold, Role::Decide)], Some("x"));
    assert_eq!((hold.word.clone(), hold.not_judged.len()), (words::HELD, 0));
    let warn = judge(true, &r, &[pattern("p", "x", Action::Warn, Role::Decide)], Some("x"));
    assert_eq!((warn.word.clone(), warn.delivers(), warn.not_judged.len()), (words::WARNED, true, 0));
    // With no decide hit the rules go to the scorer, which is not there (G9).
    let none = judge(true, &r, &[pattern("p", "y", Action::Stop, Role::Decide)], Some("x"));
    assert_eq!((none.word.clone(), none.delivers(), none.not_judged.clone()), (words::NOT_JUDGED, false, vec!["r".to_string()]));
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
        // On a send nothing is a hit and nothing is spared: no entry added loosens it, with no exemption (eg3-3).
        let (sent_before, sent_after) = (judge(true, &r, &p, None), judge(true, &r2, &p2, None));
        prop_assert!(strictness(&sent_after) >= strictness(&sent_before), "{:?} then {:?}", sent_before, sent_after);
        prop_assert!(sent_before.delivers() || !sent_after.delivers());
        // The one case the old order gives: a first `decide` hit is the verdict and spares the rules (old classify.rs);
        // then the decision stands, whatever the rules would have held.
        let decided = |p: &[Pattern]| p.iter().any(|p| p.role == Role::Decide && p.expression.is_match("x"));
        if decided(&p2) && !decided(&p) {
            prop_assert!(after.not_judged.iter().all(|n| !n.starts_with('r')), "no rule goes to the scorer: {:?}", after);
            prop_assert_eq!(after.standing.map(|(_, n)| n), Some("extra".to_string()));
            return Ok(());
        }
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

/// With nothing set an entry's name and its expression are as long as the Owner wrote them; a number he sets binds, and
/// the refusal names its key.
#[test]
fn an_entrys_name_and_expression_are_of_any_length_until_the_owner_sets_a_bound() {
    let (name, expression) = ("n".repeat(65), "x".repeat(513));
    let mut settings = defaults();
    settings.insert(
        keys::PATTERNS,
        Value::List(vec![entry(&[
            ("name", &name),
            ("expression", &expression),
            ("action", "stop"),
        ])]),
    );
    let (_, _, patterns) = in_force(&settings, &verbs::JUDGE).expect("no bound is set");
    assert_eq!(
        (patterns[0].name.as_str(), patterns[0].expression.as_str()),
        (name.as_str(), expression.as_str())
    );
    for (key, bound) in [(keys::NAME_MAX_BYTES, 64), (keys::PATTERN_MAX_BYTES, 512)] {
        let mut bounded = settings.clone();
        bounded.insert(key.clone(), Value::Int(bound));
        let refusal = in_force(&bounded, &verbs::JUDGE).unwrap_err();
        assert_eq!(refusal.word, words::RULE_UNREADABLE);
        assert!(refusal.why.contains(key.as_str()), "{refusal:?}");
    }
}

#[test]
fn the_hook_answers_every_action_but_a_warning_with_a_skip_that_names_the_entry_and_its_key_and_a_warning_with_a_note() {
    let d = declaration();
    let hook = &d.hooks[0];
    let on = |a: Action| (judge(true, &[], &[pattern("the-rule", "x", a, Role::Decide)], Some("x")), vec![pattern("the-rule", "x", a, Role::Decide)]);
    for (a, expected) in [(Action::Stop, "skip"), (Action::WriteAgain, "skip"), (Action::RouteToHelp(Tier::Concern), "skip"), (Action::Hold, "skip"), (Action::Warn, "note")] {
        let (j, p) = on(a);
        let outcomes = outcome_of(&j, &p);
        check_outcomes(hook, &outcomes).expect("declared");
        let (kind, line) = match &outcomes[..] {
            [HookOutcome::Skip { reason }] => ("skip", reason.clone()),
            [HookOutcome::Ask { question }] => ("ask", question.clone()),
            [HookOutcome::AddNote(note)] => ("note", note.clone()),
            other => panic!("{other:?}"),
        };
        assert_eq!(kind, expected, "{a:?}");
        assert!(line.contains("the-rule") && line.contains(a.word().as_str()) && line.contains(keys::PATTERNS.as_str()), "{line}");
    }
    assert_eq!(outcome_of(&judge(true, &[], &[], Some("x")), &[]), vec![HookOutcome::Continue]);
}

#[test]
fn the_hook_handed_no_key_of_its_own_refuses_as_the_verb_does_and_handed_its_keys_answers_by_the_ruling_on_g33() {
    let point = HookPoint { verb: SENDS_JUDGED[0].0.clone(), phase: Phase::Before, args: Vec::new(), result: None };
    let view = NoRows;
    let hook = |settings: &SettingsInForce| body().hook(&hooks::BEFORE_SEND, &cx(settings.clone()), &view, &point);
    // TURNED ROUND: the branch that let the send go with a note fails closed now, as the verb does.
    let refusal = hook(&SettingsInForce::new()).expect_err("a hook handed no key refuses");
    assert_eq!(refusal.word, words::RULES_NOT_HANDED);
    assert!(in_force(&SettingsInForce::new(), &hooks::BEFORE_SEND).is_err());
    // `egress.on` without one of the lists read no rule: refused, never "no rule".
    for absent in [keys::RULES, keys::PATTERNS] {
        let mut settings = defaults();
        settings.remove(&absent);
        assert_eq!(hook(&settings).expect_err("a list key absent").word, words::RULES_NOT_HANDED, "{absent}");
    }
    // Nothing in force: Continue, no note.
    assert_eq!(hook(&defaults()).unwrap(), vec![HookOutcome::Continue]);
    let with = |rules: Vec<Value>, patterns: Vec<Value>| {
        let mut settings = defaults();
        settings.insert(keys::RULES, Value::List(rules));
        settings.insert(keys::PATTERNS, Value::List(patterns));
        settings
    };
    // A decide pattern that stops: the send does not go, and the line names the pattern, its key, and why.
    let stop = with(Vec::new(), vec![entry(&[("name", "card-number"), ("expression", "4[0-9]{15}"), ("action", "stop"), ("role", "decide")])]);
    let [HookOutcome::Skip { reason }] = &hook(&stop).unwrap()[..] else { panic!("a skip") };
    assert!(reason.contains("card-number") && reason.contains(keys::PATTERNS.as_str()) && reason.contains("not handed to the pack"), "{reason}");
    // A rule that holds when not judged: a skip that names the rule and its key, never an ask (G68).
    let hold = with(vec![entry(&[("name", "r"), ("rule", "no secret"), ("action", "stop"), ("when_not_judged", "hold")])], Vec::new());
    let [HookOutcome::Skip { reason }] = &hook(&hold).unwrap()[..] else { panic!("a skip") };
    assert!(reason.contains("`r`") && reason.contains(keys::RULES.as_str()), "{reason}");
    // A rule that delivers when not judged: the send goes with the note that names it.
    let deliver = with(vec![entry(&[("name", "r"), ("rule", "no secret"), ("action", "stop")])], Vec::new());
    let [HookOutcome::AddNote(note)] = &hook(&deliver).unwrap()[..] else { panic!("a note") };
    assert!(note.starts_with(words::NOT_JUDGED.as_str()) && note.contains('r'), "{note}");
    // A log pattern: nothing.
    let log = with(Vec::new(), vec![entry(&[("name", "seen"), ("expression", "x"), ("action", "stop"), ("role", "log")])]);
    assert_eq!(hook(&log).unwrap(), vec![HookOutcome::Continue]);
    // An empty reach is the guard switched off.
    let mut off = stop.clone();
    off.insert(keys::REACH, Value::List(Vec::new()));
    assert_eq!(hook(&off).unwrap(), vec![HookOutcome::Continue]);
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
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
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

#[test]
fn a_route_to_help_needs_the_row_the_text_comes_from_and_an_act_for_a_person() {
    let mut settings = defaults();
    settings.insert(keys::PATTERNS, Value::List(vec![entry(&[("name", "concern-words"), ("expression", "cannot go on"), ("action", "route_to_help"), ("role", "decide")])]));
    let input = |about: Option<core_pack_api::rows::store::RowKey>| {
        let args = postcard::to_allocvec(&crate::forms::JudgeArgs { text: "I cannot go on".into(), about }).expect("the arguments encode");
        postcard::to_allocvec(&core_pack_api::ActInput { args, ..Default::default() }).expect("the frame encodes")
    };
    let refusal = body().call(&verbs::JUDGE, &cx(settings.clone()), &NoRows, &input(None), &NoCore).expect_err("no source row");
    assert_eq!(refusal.word, words::SOURCE_REQUIRED);
    assert!(refusal.why.contains("concern-words") && refusal.why.contains("about"), "{refusal:?}");
    // An act for a pack (or a machine) names no person concerned: refused before any row is written.
    let about = core_pack_api::rows::store::RowKey::by_id(kinds::HELP, id("turn"));
    let mut for_a_pack = cx(settings);
    for_a_pack.for_whom = Holder { kind: HolderKind::Pack, id: id("pack") };
    let refusal = body().call(&verbs::JUDGE, &for_a_pack, &NoRows, &input(Some(about)), &NoCore).expect_err("no person concerned");
    assert_eq!(refusal.word, words::NO_PERSON_CONCERNED);
}

// A caller at one place could be handed another place's help row, naming who was concerned.
#[test]
fn a_help_row_out_of_reach_of_the_calls_place_reads_as_not_there() {
    use core_pack_api::rows::store::{Draft, Row, Stamp};
    struct OneRow(Option<Row>);
    impl core_pack_api::rows::store::View for OneRow {
        fn get(&self, _: &core_pack_api::rows::store::RowKey) -> Option<Row> {
            self.0.clone()
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    let act = cx(SettingsInForce::new());
    let stamp = Stamp { who: id("ann"), when: Moment(1), basis: id("act"), machine: id("machine") };
    let help_row = |place: Place| {
        let row = crate::forms::HelpRow { act: id("judged"), rule: "concern-words".into(), tier: Tier::Concern, person: id("ann") };
        let draft = Draft::in_form(core_pack_api::rows::store::RowKey::by_id(kinds::HELP, id("judged")), kinds::HELP, place, &row).expect("the help row encodes");
        Row::new(draft.kind, draft.place, stamp, draft.body)
    };
    let read = |place: Place| {
        let key = core_pack_api::rows::store::RowKey::by_id(kinds::HELP, id("judged"));
        let args = postcard::to_allocvec(&crate::forms::HelpReadArgs { key }).expect("the arguments encode");
        let input = postcard::to_allocvec(&core_pack_api::ActInput { args, ..Default::default() }).expect("the frame encodes");
        let answer = body().call(&verbs::HELP_READ, &act, &OneRow(Some(help_row(place))), &input, &NoCore).expect("the read is answered");
        postcard::from_bytes::<Vec<crate::forms::HelpRow>>(&answer.output).expect("the help rows read")
    };
    let mut outside = act.place;
    outside.project = Axis::One(id("other project"));
    assert_eq!(read(outside), Vec::<crate::forms::HelpRow>::new(), "a row out of reach reads as not there");
    assert_eq!(read(act.place).len(), 1, "a row at the call's place is answered");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 3909f04424e96bd7a43ff5da5532619cb040338bdc49ebba4acfc49c2a70aafa");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
