//! The pure parts, the declaration, and the body on a bench over the real store (the Gate's place taken by `apply`).

use crate::forms::{BudgetHit, TellArgs, TellRow, Told, period_prefix};
use crate::ladder::{Level, Mark, Tells, default_levels, levels_value, percent_used, read_levels, step};
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Change, Stamp, View};
use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, HookOutcome, HookPoint, Phase, SettingsInForce};
use core_store::{Store, WriteHandle};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("budget.test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

// ------------------------------------------------------------------------------------------------
// The words: COPY of crates/oneiron-model/src/llm/budget/templates.rs, byte for byte.
// ------------------------------------------------------------------------------------------------

#[test]
fn the_four_texts_are_the_old_templates_word_for_word() {
    assert_eq!(texts::PLAN, "Budget is at or above 80%. Re-rank the remaining work by value, keep quality honest, and make a compact PLAN for what still deserves compute.");
    assert_eq!(texts::LAND, "Budget is at or above 95%. Enter LAND: start no new work, write durable checkpoints, and list unfinished work as cold-resumable TODOs. An incomplete-but-honest checkpoint is a successful landing.");
    assert_eq!(texts::OWNER_DIGEST, "Explain the budget stop clearly, summarize what landed, name unfinished work, and offer explicit choices: suspend, continue locally, or approve overdraft where policy allows.");
    assert_eq!(texts::RESUME_PREAMBLE, "Resume from the last budget landing checkpoint. Treat already-completed steps as done, preserve the user's quality bar, and spend only against a fresh lease.");
}

// ------------------------------------------------------------------------------------------------
// The declaration.
// ------------------------------------------------------------------------------------------------

#[test]
fn the_declaration_validates_joins_the_core_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    let core = core_pack_api::Declaration::new(core_pack::CORE, core_pack_api::Version::new(0, 0, 1));
    let tables = core_pack::put_together(&core, &[d.clone()]).expect("it fits a build of the core with no change to it");
    assert_eq!(tables.verbs_of(&PACK).count(), 2);
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn no_verb_declares_money_and_no_key_is_risky_or_refuses_work() {
    // Sentence 7's second half: no verb of this pack declares money or changes a count; ruling (a): both keys NORMAL.
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none() && !v.can_make_money_leave()));
    assert!(d.keys.iter().all(|k| k.set_by.is_normal()));
    assert_eq!(d.effects.len(), 1);
    assert!(!d.effects[0].guarded);
}

#[test]
fn the_default_levels_are_the_old_thresholds_and_read_back() {
    let shares: Vec<u8> = default_levels().iter().map(|l| l.share).collect();
    assert_eq!(shares, [50, 80, 95]);
    assert_eq!(read_levels(&levels_value(&default_levels())).unwrap(), default_levels());
    let key = declaration().keys.into_iter().find(|k| k.name == keys::LEVELS).unwrap();
    assert_eq!(read_levels(&key.default).unwrap(), default_levels());
    // The old Silent50 gives no words; Plan80 and Land95 give theirs.
    let words: Vec<Option<&str>> = default_levels().iter().map(Level::words).collect();
    assert_eq!(words, [None, Some(texts::PLAN), Some(texts::LAND)]);
}

#[test]
fn levels_that_cannot_be_read_are_refused_with_why() {
    let level = |share: i64, tells: &str| {
        Value::Map([("share".to_owned(), Value::Int(share)), ("word".to_owned(), Value::Text("w".into())), ("tells".to_owned(), Value::Text(tells.into()))].into_iter().collect())
    };
    assert!(read_levels(&Value::Int(3)).is_err());
    assert!(read_levels(&Value::List(vec![level(101, "agent")])).is_err());
    assert!(read_levels(&Value::List(vec![level(-1, "agent")])).is_err());
    assert!(read_levels(&Value::List(vec![level(60, "everyone")])).is_err());
    assert!(read_levels(&Value::List(vec![level(60, "agent"), level(60, "nobody")])).is_err());
    let read = read_levels(&Value::List(vec![level(90, "agent"), level(10, "nobody")])).unwrap();
    assert_eq!(read.iter().map(|l| l.share).collect::<Vec<_>>(), [10, 90], "lowest first, whatever the order written");
}

// ------------------------------------------------------------------------------------------------
// The ladder: PORT of crates/oneiron-model/src/llm/budget/ladders.rs, as properties.
// ------------------------------------------------------------------------------------------------

fn marks_of(passed: &[u8], cap: u64) -> Vec<Mark> {
    passed.iter().map(|&share| Mark { share, cap }).collect()
}

proptest! {
    /// `ledger.rs::percent_used`: whole percent rounded down, at most 100, a cap of zero is 100, no overflow.
    #[test]
    fn the_share_is_the_old_percent_used(used in any::<u64>(), cap in any::<u64>()) {
        let share = percent_used(used, cap);
        let old = if cap == 0 { 100 } else { (u128::from(used) * 100 / u128::from(cap)).min(100) as u8 };
        prop_assert_eq!(share, old);
    }

    /// A level fires once: the marks a step writes make the same step give nothing; held plus spent saturates.
    #[test]
    fn a_level_fires_once(held in any::<u64>(), spent in any::<u64>(), cap in 1u64..1_000_000) {
        let first = step(&default_levels(), held, spent, cap, &[]);
        let again = step(&default_levels(), held, spent, cap, &marks_of(&first.passed, cap));
        prop_assert!(again.is_empty());
        prop_assert_eq!(again.words, None);
    }

    /// Levels fire lowest first; a step that passes two gives the higher one's words; the payer is told at `land`.
    #[test]
    fn levels_fire_lowest_first_and_the_highest_words_are_given(from in 0u64..=100, to in 0u64..=100) {
        let marked: Vec<u8> = default_levels().iter().map(|l| l.share).filter(|s| u64::from(*s) <= from).collect();
        let s = step(&default_levels(), to, 0, 100, &marks_of(&marked, 100));
        let expect: Vec<u8> = [50u8, 80, 95].into_iter().filter(|l| u64::from(*l) <= to && u64::from(*l) > from).collect();
        prop_assert_eq!(&s.passed, &expect);
        let words = default_levels().into_iter().filter(|l| expect.contains(&l.share)).filter_map(|l| l.words()).last();
        prop_assert_eq!(s.words, words);
        prop_assert_eq!(s.payer_told, expect.contains(&95));
    }

    /// A hold given back at the same cap removes no mark and tells nothing; taken again, it tells nothing either.
    #[test]
    fn a_hold_given_back_tells_nothing(high in 50u64..=100, back in 0u64..=100) {
        let low = high.saturating_sub(back);
        let first = step(&default_levels(), high, 0, 100, &[]);
        let marks = marks_of(&first.passed, 100);
        prop_assert!(step(&default_levels(), low, 0, 100, &marks).is_empty());
        prop_assert!(step(&default_levels(), high, 0, 100, &marks).is_empty());
    }

    /// A cap raised: the marks above the present share are removed, the rest measured again, none told twice.
    #[test]
    fn a_new_cap_removes_the_marks_above_the_share(used in 0u64..=100, cap in 1u64..=400) {
        let marks = marks_of(&[50, 80, 95], 100);
        let s = step(&default_levels(), used, 0, cap, &marks);
        let share = percent_used(used, cap);
        if cap == 100 {
            prop_assert!(s.removed.is_empty() && s.remeasured.is_empty());
        } else {
            prop_assert_eq!(s.removed, [50u8, 80, 95].into_iter().filter(|m| *m > share).collect::<Vec<_>>());
            prop_assert_eq!(s.remeasured, [50u8, 80, 95].into_iter().filter(|m| *m <= share).collect::<Vec<_>>());
        }
        prop_assert!(s.passed.is_empty(), "a mark that stands or is removed is never passed again in the same step");
    }
}

#[test]
fn a_quiet_level_is_marked_and_gives_no_words() {
    let s = step(&default_levels(), 60, 0, 100, &[]);
    assert_eq!((s.passed, s.words, s.payer_told), (vec![50], None, false));
}

#[test]
fn a_level_that_tells_nobody_gives_no_words_whatever_its_word() {
    assert_eq!(Level::new(80, "plan", Tells::Nobody).words(), None);
}

// ------------------------------------------------------------------------------------------------
// The body on a bench: the real store, a batch applied as the Gate's commit will.
// ------------------------------------------------------------------------------------------------

struct NoCalls;

impl CoreCalls for NoCalls {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> core_pack_api::InnerCall {
        core_pack_api::InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {verb}")))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test stages bytes"))
    }
    fn read_blob(&self, _: &dyn View, _: &core_pack_api::rows::store::RowKey, _: &core_pack_api::rows::store::BlobHash, _: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test reads bytes"))
    }
    fn call_port(&self, call: &core_pack_api::PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
        core_pack_api::PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {}", call.port)))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!("the budget pack reaches no Memory move")
    }
}

const LINE: &[u8] = b"stand-in-line-0001";

struct Bench {
    store: Store,
    write: WriteHandle,
    body: BudgetBody,
    acts: u64,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write, body: body(), acts: 0 }
    }

    fn place() -> Place {
        Place { world: id("world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id("project")) }
    }

    fn cx(&mut self, actor: Holder) -> ActContext {
        self.acts += 1;
        let settings: SettingsInForce = declaration().keys.into_iter().map(|k| (k.name, k.default)).collect();
        let at = Moment(1_000 + self.acts);
        ActContext { actor, for_whom: actor, place: Bench::place(), settings, at, act: id(&format!("act-{}", self.acts)), scope: ScopeValue::nothing(actor.id, at) }
    }

    /// The hook at the moment `BudgetHit`, as the pack's own act.
    fn hit(&mut self, held: u64, spent: u64, cap: u64, period: u64) -> Vec<HookOutcome> {
        let cx = self.cx(pack_holder(&PACK));
        let args = postcard::to_allocvec(&BudgetHit { line: LINE.to_vec(), period, held, spent, cap }).unwrap();
        let point = HookPoint { verb: HOOK_LEVEL, phase: Phase::After, args, result: None };
        self.body.hook(&HOOK_LEVEL, &cx, &self.store.snapshot(), &point).expect("the hook answers")
    }

    /// The enqueued `budget.tell` run as the pack's own act, its batch applied.
    fn tell(&mut self, input: &[u8], actor: Holder) -> Result<Told, Refusal> {
        let cx = self.cx(actor);
        let answer = self.body.call(&verbs::TELL, &cx, &self.store.snapshot(), input, &NoCalls)?;
        let stamp = Stamp { who: cx.actor.id, when: cx.at, basis: cx.act, machine: id("machine") };
        self.write.apply(Change::from_batch(answer.batch, &stamp)).expect("the batch lands");
        Ok(postcard::from_bytes(&answer.output).unwrap())
    }

    /// A hit and, when the hook enqueued it, the tell. Answers the notes the agent was given.
    fn moment(&mut self, held: u64, spent: u64, cap: u64, period: u64) -> Vec<String> {
        let mut notes = Vec::new();
        for outcome in self.hit(held, spent, cap, period) {
            match outcome {
                HookOutcome::AddNote(text) => notes.push(text),
                HookOutcome::Enqueue { verb, input } if verb == verbs::TELL => {
                    self.tell(&input, pack_holder(&PACK)).expect("the pack's own tell is done");
                }
                other => panic!("an outcome the hook does not declare: {other:?}"),
            }
        }
        notes
    }

    fn marks(&self, period: u64) -> Vec<u8> {
        let prefix = period_prefix(LINE, period);
        self.store.snapshot().scan(&kinds::TABLE_TOLD, &prefix).into_iter().map(|(k, _)| *k.last().unwrap()).collect()
    }
}

#[test]
fn holds_of_thirty_thirty_thirty_mark_fifty_and_eighty_and_give_plan_once() {
    let mut b = Bench::new();
    assert!(b.moment(30, 0, 100, 1).is_empty());
    assert!(b.moment(60, 0, 100, 1).is_empty(), "the quiet level tells nobody");
    assert_eq!(b.moment(90, 0, 100, 1), [texts::PLAN]);
    assert_eq!(b.marks(1), [50, 80]);
    assert!(b.moment(90, 0, 100, 1).is_empty(), "plan is given once");
}

#[test]
fn one_settle_from_forty_to_ninety_six_gives_land_once_and_writes_every_mark() {
    let mut b = Bench::new();
    b.moment(40, 0, 100, 1);
    assert_eq!(b.moment(0, 96, 100, 1), [texts::LAND]);
    assert_eq!(b.marks(1), [50, 80, 95]);
    let row: TellRow = b.store.snapshot().get(&forms::told_key(LINE, 1, 95)).unwrap().read_in_form().unwrap();
    assert!(row.payer_told && row.agent_told);
}

#[test]
fn a_raised_cap_and_a_new_period_tell_again() {
    let mut b = Bench::new();
    b.moment(90, 0, 100, 1);
    assert!(b.moment(90, 0, 200, 1).is_empty());
    assert!(b.marks(1).is_empty(), "every mark sat above 45 percent of 200");
    assert_eq!(b.moment(170, 0, 200, 1), [texts::PLAN]);
    assert!(b.marks(2).is_empty(), "a new period starts with no marks");
    assert_eq!(b.moment(90, 0, 100, 2), [texts::PLAN]);
}

#[test]
fn two_moments_before_the_first_tell_commits_write_each_mark_once() {
    let mut b = Bench::new();
    let enqueued = |outcomes: Vec<HookOutcome>| outcomes.into_iter().find_map(|o| if let HookOutcome::Enqueue { input, .. } = o { Some(input) } else { None }).unwrap();
    let first = enqueued(b.hit(90, 0, 100, 1));
    let second = enqueued(b.hit(91, 0, 100, 1));
    assert_eq!(b.tell(&first, pack_holder(&PACK)).unwrap().marks_written, 2);
    assert_eq!(b.tell(&second, pack_holder(&PACK)).unwrap(), Told::default());
}

#[test]
fn a_tell_by_hand_is_refused_whoever_calls_it() {
    let mut b = Bench::new();
    let args = TellArgs { line: LINE.to_vec(), period: 1, cap: 100, passed: vec![95], payer_told: true, removed: vec![], remeasured: vec![] };
    let input = ActInput { args: postcard::to_allocvec(&args).unwrap(), ..ActInput::default() }.encode();
    let person = Holder { kind: HolderKind::Person, id: id("a person") };
    assert_eq!(b.tell(&input, person).unwrap_err().word, words::TELL_IS_THE_HOOKS);
    assert_eq!(b.tell(&input, pack_holder(&Name::new("another"))).unwrap_err().word, words::TELL_IS_THE_HOOKS);
    assert!(b.marks(1).is_empty());
}
