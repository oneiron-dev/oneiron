//! The pure parts, the declaration, and the body on a bench over the real store (the Gate's place taken by `apply`).

use crate::forms::{BudgetHit, Passed, Said, TellArgs, TellRow, Told, cap_prefix, told_key};
use crate::ladder::{Level, Tells, default_levels, levels_in_force, levels_value, percent_used, read_levels, step};
use crate::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Change, Stamp, View};
use core_pack_api::{ActContext, ActInput, Callers, CompiledBody, CoreCalls, HookOutcome, HookPoint, Phase, SettingsInForce, WorkTry};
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
    assert_eq!(tables.verbs_of(&PACK).count(), 3);
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn budget_tell_is_an_entry_only_the_core_calls_and_the_one_power_the_pack_asks() {
    let d = declaration();
    let [tell, change, read] = d.verbs.as_slice() else { panic!("three verbs: {:?}", d.verbs) };
    assert_eq!((&tell.name, tell.callers), (&verbs::TELL, Callers::CoreOnly));
    assert_eq!((&change.name, change.callers), (&verbs::LIMITS_CHANGE, Callers::HoldersOfPower));
    assert_eq!((&read.name, read.callers), (&verbs::LIMITS_READ, Callers::HoldersOfPower));
    assert_eq!(d.work.iter().map(|w| &w.name).collect::<Vec<_>>(), [&verbs::TELL], "the hook enqueues work of this one kind");
    assert_eq!(d.grant_asked.powers.iter().collect::<Vec<_>>(), [&verbs::TELL], "no read of Memory is asked: the view serves the pack's own table");
}

#[test]
fn no_verb_declares_money_and_no_key_is_risky_or_refuses_work() {
    // Sentence 7's second half: no verb of this pack declares money or changes a count; ruling (a): both keys NORMAL.
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none() && !v.can_make_money_leave()));
    assert!(d.keys.iter().all(|k| k.set_by.is_normal()));
    assert_eq!(d.effects.len(), 2);
    assert!(d.effects.iter().all(|e| !e.guarded));
}

// ------------------------------------------------------------------------------------------------
// The signed limits: the declaration, the forms and the words.
// ------------------------------------------------------------------------------------------------

#[test]
fn the_limits_verbs_stand_under_their_own_powers_and_reach_one_unguarded_effect() {
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::rows::store::Shape;
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let verb = |name: &Name| {
        let found = d.verbs.iter().find(|v| &v.name == name);
        found.expect("declared").clone()
    };
    let (change, read) = (verb(&verbs::LIMITS_CHANGE), verb(&verbs::LIMITS_READ));
    assert_eq!(change.power, verbs::LIMITS_CHANGE);
    let class = REVERSIBLE_WORK;
    assert_eq!(change.access, Access::Write { class, undo: Undo::Unstated });
    assert_eq!(change.effects, [EFFECT_LIMITS_ROWS]);
    assert_eq!(change.input, forms::names::LIMITS_CHANGE);
    assert_eq!(change.output, forms::names::LIMITS_ENTRY);
    assert_eq!(read.power, verbs::LIMITS_READ);
    assert_eq!(read.access, Access::Read);
    assert!(read.effects.is_empty());
    assert_eq!(read.input, forms::names::NOTHING);
    assert_eq!(read.output, forms::names::LIMITS_SNAPSHOT);
    assert!(d.effects.iter().any(|e| e.name == EFFECT_LIMITS_ROWS && !e.guarded));
    let limits = d.kinds.iter().find(|k| k.name == kinds::LIMITS).expect("the kind");
    assert_eq!((&limits.table, &limits.shape), (&kinds::TABLE_LIMITS, &Shape::Table));
    let asked: Vec<_> = d.grant_asked.powers.iter().collect();
    assert_eq!(asked, [&verbs::TELL], "the pack asks no power of the limits for itself");
}

#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let mut walked = core_pack_api::FormNames::default();
    crate::forms(&mut walked);
    assert_eq!(walked.against(&declaration()), Ok(6));
}

#[test]
fn each_error_of_the_policy_ends_in_its_own_declared_word() {
    use crate::policy::Error;
    let errors = [
        Error::Unauthenticated,
        Error::Invalid,
        Error::Conflict,
        Error::Widening,
        Error::WrongUnit,
        Error::Overflow,
    ];
    let said: Vec<Name> = errors.iter().map(crate::limits::word).collect();
    let names = ["unauthenticated", "invalid", "conflict", "widening", "wrong_unit", "overflow"];
    let expected = names.map(|n| Name::parse(&format!("budget.limits_{n}")).unwrap());
    assert_eq!(said, expected);
    let declared = declaration().words.error_words;
    let in_both = |w: &Name| words::ERRORS.contains(w) && declared.contains(w);
    assert!(said.iter().all(in_both), "each word is declared");
}

#[test]
fn the_default_levels_are_the_old_thresholds_and_read_back() {
    let shares: Vec<u8> = default_levels().iter().map(|l| l.share).collect();
    assert_eq!(shares, [50, 80, 95]);
    assert_eq!(read_levels(&levels_value(&default_levels())).unwrap(), default_levels());
    let key = declaration().keys.into_iter().find(|k| k.name == keys::LEVELS).unwrap();
    assert_eq!(read_levels(&key.default).unwrap(), default_levels());
    // The old Silent50 gives no words; Plan80 and Land95 give theirs.
    let said: Vec<Said> = default_levels().iter().map(Level::says).collect();
    assert_eq!(said, [Said::Nothing, Said::Plan, Said::Land]);
    assert_eq!(said.into_iter().map(Said::text).collect::<Vec<_>>(), [None, Some(texts::PLAN), Some(texts::LAND)]);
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

fn shares(passed: &[Passed]) -> Vec<u8> {
    passed.iter().map(|p| p.share).collect()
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
        let again = step(&default_levels(), held, spent, cap, &shares(&first.passed));
        prop_assert!(again.passed.is_empty());
        prop_assert_eq!(again.said, Said::Nothing);
    }

    /// Levels fire lowest first; a step that passes two gives the higher one's words; the payer is owed at `land`.
    #[test]
    fn levels_fire_lowest_first_and_the_highest_words_are_given(from in 0u64..=100, to in 0u64..=100) {
        let marked: Vec<u8> = default_levels().iter().map(|l| l.share).filter(|s| u64::from(*s) <= from).collect();
        let s = step(&default_levels(), to, 0, 100, &marked);
        let expect: Vec<u8> = [50u8, 80, 95].into_iter().filter(|l| u64::from(*l) <= to && u64::from(*l) > from).collect();
        prop_assert_eq!(&shares(&s.passed), &expect);
        let said = default_levels().into_iter().filter(|l| expect.contains(&l.share)).map(|l| l.says()).filter(|s| *s != Said::Nothing).last();
        prop_assert_eq!(s.said, said.unwrap_or_default());
        prop_assert_eq!(s.passed.iter().filter(|p| p.payer_owed).map(|p| p.share).collect::<Vec<_>>(), expect.iter().copied().filter(|l| *l == 95).collect::<Vec<_>>());
        prop_assert!(s.passed.iter().filter(|p| p.agent_told).count() <= 1, "of two levels passed in one step only the higher one's words are given");
    }

    /// A hold given back at the same cap tells nothing; taken again, it tells nothing either.
    #[test]
    fn a_hold_given_back_tells_nothing(high in 50u64..=100, back in 0u64..=100) {
        let low = high.saturating_sub(back);
        let told = shares(&step(&default_levels(), high, 0, 100, &[]).passed);
        prop_assert!(step(&default_levels(), low, 0, 100, &told).passed.is_empty());
        prop_assert!(step(&default_levels(), high, 0, 100, &told).passed.is_empty());
    }

    /// Sentence 3, on the bench: at a changed cap the first hold or settle tells every level at or under the new
    /// share anew, whatever was told under the cap before, and no mark of the cap before is removed.
    #[test]
    fn a_changed_cap_tells_the_levels_passed_anew_and_removes_no_mark(before in 0u64..=100, cap in 101u64..=400, after in 0u64..=400) {
        let mut b = Bench::new();
        b.moment(before, 0, 100, 1);
        let under_the_old_cap = b.marks(1, 100);
        let notes = b.moment(after, 0, cap, 1);
        let share = percent_used(after, cap);
        prop_assert_eq!(b.marks(1, cap), [50u8, 80, 95].into_iter().filter(|l| *l <= share).collect::<Vec<_>>());
        let words = if share >= 95 { vec![texts::LAND] } else if share >= 80 { vec![texts::PLAN] } else { vec![] };
        prop_assert_eq!(notes, words);
        prop_assert_eq!(b.marks(1, 100), under_the_old_cap);
    }
}

#[test]
fn a_quiet_level_is_marked_and_gives_no_words() {
    let s = step(&default_levels(), 60, 0, 100, &[]);
    assert_eq!((s.passed, s.said), (vec![Passed { share: 50, agent_told: false, payer_owed: false }], Said::Nothing));
}

#[test]
fn a_level_that_tells_nobody_gives_no_words_whatever_its_word() {
    assert_eq!(Level::new(80, "plan", Tells::Nobody).says(), Said::Nothing);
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
    fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
        None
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
    /// The word the receipt of the last tell would end in.
    ended_in: Option<Name>,
    /// A value of `budget.levels` in force in place of the default.
    levels: Option<Value>,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write, body: body(), acts: 0, ended_in: None, levels: None }
    }

    fn place() -> Place {
        Place { world: id("world"), facet: Axis::Whole, relationship: Axis::Whole, project: Axis::One(id("project")) }
    }

    fn cx(&mut self, actor: Holder) -> ActContext {
        self.acts += 1;
        let settings: SettingsInForce = declaration().keys.into_iter().map(|k| (k.name, self.levels.clone().unwrap_or(k.default))).collect();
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

    /// One try of the work `budget.tell` as the core runs it: its frame around the bytes the hook gave, the pack's
    /// own act, the batch applied. Answers the count and the word the receipt would end in.
    fn tell(&mut self, bytes: &[u8]) -> Result<(Told, Option<Name>), Refusal> {
        let cx = self.cx(pack_holder(&PACK));
        let work = WorkTry { key: b"stand-in-work-0001".to_vec(), bytes: bytes.to_vec(), number: 1, left: None };
        let input = ActInput { args: postcard::to_allocvec(&work).unwrap(), ..ActInput::default() }.encode();
        let answer = self.body.call(&verbs::TELL, &cx, &self.store.snapshot(), &input, &NoCalls)?;
        let stamp = Stamp { who: cx.actor.id, when: cx.at, basis: cx.act, machine: id("machine") };
        self.write.apply(Change::from_batch(answer.batch, &stamp)).expect("the batch lands");
        Ok((postcard::from_bytes(&answer.output).unwrap(), answer.ends_in))
    }

    /// A hit and, when the hook enqueued it, the tell. Answers the notes the agent was given.
    fn moment(&mut self, held: u64, spent: u64, cap: u64, period: u64) -> Vec<String> {
        let mut notes = Vec::new();
        for outcome in self.hit(held, spent, cap, period) {
            match outcome {
                HookOutcome::AddNote(text) => notes.push(text),
                HookOutcome::Enqueue { verb, input } if verb == verbs::TELL => self.ended_in = self.tell(&input).expect("the pack's own tell is done").1,
                other => panic!("an outcome the hook does not declare: {other:?}"),
            }
        }
        notes
    }

    /// The shares marked for the line in a period under a cap.
    fn marks(&self, period: u64, cap: u64) -> Vec<u8> {
        self.store.snapshot().scan(&kinds::TABLE_TOLD, &cap_prefix(LINE, period, cap)).into_iter().map(|(k, _)| *k.last().unwrap()).collect()
    }

    fn mark(&self, period: u64, cap: u64, share: u8) -> TellRow {
        self.store.snapshot().get(&told_key(LINE, period, cap, share)).expect("the mark stands").read_in_form().expect("a mark reads")
    }
}

/// What a hit gave: the notes, and the bytes of the enqueued work.
fn given(outcomes: Vec<HookOutcome>) -> (Vec<String>, Vec<u8>) {
    let mut notes = Vec::new();
    let mut work = Vec::new();
    for outcome in outcomes {
        match outcome {
            HookOutcome::AddNote(text) => notes.push(text),
            HookOutcome::Enqueue { input, .. } => work = input,
            other => panic!("an outcome the hook does not declare: {other:?}"),
        }
    }
    (notes, work)
}

#[test]
fn holds_of_thirty_thirty_thirty_mark_fifty_and_eighty_and_give_plan_once() {
    let mut b = Bench::new();
    assert!(b.moment(30, 0, 100, 1).is_empty());
    assert!(b.moment(60, 0, 100, 1).is_empty(), "the quiet level tells nobody");
    assert_eq!(b.ended_in, Some(receipts::TOLD), "a mark with no words ends in budget.told");
    assert_eq!(b.moment(90, 0, 100, 1), [texts::PLAN]);
    assert_eq!(b.ended_in, Some(receipts::PLAN));
    assert_eq!(b.marks(1, 100), [50, 80]);
    assert!(b.moment(90, 0, 100, 1).is_empty(), "plan is given once");
}

#[test]
fn one_settle_from_forty_to_ninety_six_gives_land_once_and_writes_every_mark() {
    let mut b = Bench::new();
    b.moment(40, 0, 100, 1);
    assert_eq!(b.moment(0, 96, 100, 1), [texts::LAND]);
    assert_eq!(b.ended_in, Some(receipts::LAND));
    assert_eq!(b.marks(1, 100), [50, 80, 95]);
    // The payer is OWED a notice at the last level: none exists (G84), and no mark says he was told.
    let (plan, land) = (b.mark(1, 100, 80), b.mark(1, 100, 95));
    assert_eq!((land.agent_told, land.payer_owed), (true, true));
    assert_eq!((plan.agent_told, plan.payer_owed), (false, false), "the higher level's words were given, not plan's");
    assert!(b.moment(0, 96, 100, 1).is_empty(), "land is given once");
}

#[test]
fn a_raise_from_100_to_200_at_ninety_held_then_one_hold_to_170_tells_plan_anew() {
    let mut b = Bench::new();
    assert_eq!(b.moment(90, 0, 100, 1), [texts::PLAN]);
    // The cap is raised to 200 with 90 held. No moment fires for the raise: the next one is the hold to 170.
    assert_eq!(b.moment(170, 0, 200, 1), [texts::PLAN], "80 percent of the new cap was passed anew");
    assert_eq!(b.marks(1, 200), [50, 80]);
    assert_eq!(b.marks(1, 100), [50, 80], "no mark of the cap before is removed: nothing to come back from another machine");
    assert!(b.moment(175, 0, 200, 1).is_empty(), "and told once under the new cap");
}

#[test]
fn a_new_period_starts_with_no_marks_and_tells_again() {
    let mut b = Bench::new();
    b.moment(90, 0, 100, 1);
    assert!(b.marks(2, 100).is_empty());
    assert_eq!(b.moment(90, 0, 100, 2), [texts::PLAN]);
}

#[test]
fn two_moments_before_the_first_tell_runs_write_each_mark_once_and_give_the_words_twice() {
    // NEED[BUDGET-N4]: sentences 1 and 4 say the words are given ONCE. The mark lands when the core runs the
    // entry, at the tick after the act; a second hold before that tick is given the same words. This test says what
    // the pack does today; it turns round when the mark lands in the commit of the act that passed the level.
    let mut b = Bench::new();
    let (first_notes, first) = given(b.hit(90, 0, 100, 1));
    let (second_notes, second) = given(b.hit(91, 0, 100, 1));
    assert_eq!((first_notes, second_notes), (vec![texts::PLAN.to_owned()], vec![texts::PLAN.to_owned()]));
    assert_eq!(b.tell(&first).unwrap(), (Told { marks_written: 2 }, Some(receipts::PLAN)));
    assert_eq!(b.tell(&second).unwrap(), (Told::default(), None), "the second piece writes no mark and its receipt ends in no word");
    assert_eq!(b.marks(1, 100), [50, 80]);
}

#[test]
fn a_telling_with_a_share_over_100_out_of_order_twice_or_too_long_is_refused_and_writes_nothing() {
    let mut b = Bench::new();
    let passed = |shares: &[u8]| shares.iter().map(|&share| Passed { share, agent_told: false, payer_owed: false }).collect::<Vec<_>>();
    let telling = |line: &[u8], shares: &[u8]| postcard::to_allocvec(&TellArgs { line: line.to_vec(), period: 1, cap: 100, passed: passed(shares), said: Said::Nothing }).unwrap();
    let too_many: Vec<u8> = (0..=crate::body::MOST_LEVELS as u8).collect();
    let long_line = vec![7u8; crate::body::MOST_LINE_KEY_BYTES + 1];
    for bytes in [telling(LINE, &[101]), telling(LINE, &[80, 50]), telling(LINE, &[50, 50]), telling(LINE, &too_many), telling(&long_line, &[50]), b"not a telling".to_vec()] {
        assert_eq!(b.tell(&bytes).unwrap_err().word, words::INPUT_UNREADABLE);
    }
    // Bytes that are not the core's frame of a try never reach the reading of a telling.
    let cx = b.cx(pack_holder(&PACK));
    let by_hand = ActInput { args: telling(LINE, &[50]), ..ActInput::default() }.encode();
    assert!(b.body.call(&verbs::TELL, &cx, &b.store.snapshot(), &by_hand, &NoCalls).is_err());
    assert!(b.store.snapshot().scan(&kinds::TABLE_TOLD, &[]).is_empty());
}

#[test]
fn an_empty_or_unreadable_list_of_levels_still_tells_at_the_default_last_level() {
    let last = vec![Level::new(95, "land", Tells::AgentAndPayer)];
    assert_eq!(levels_in_force(None), last);
    for slip in [Value::List(vec![]), Value::Int(3), Value::List(vec![Value::Text("eighty".into())])] {
        assert_eq!(levels_in_force(Some(&slip)), last);
        // Through the hook and the entry: no word of `plan` at 90, and at 96 the payer is owed his notice.
        let mut b = Bench::new();
        b.levels = Some(slip);
        assert!(b.moment(90, 0, 100, 1).is_empty());
        assert_eq!(b.moment(96, 0, 100, 1), [texts::LAND]);
        assert!(b.mark(1, 100, 95).payer_owed);
    }
    assert_eq!(levels_in_force(Some(&levels_value(&default_levels()))), default_levels(), "a list that reads stands as it is");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 fd571f3ebff9a15b3b581c722f31be2e3949e5c5ed25cb63c0946a7bde06c42c",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
