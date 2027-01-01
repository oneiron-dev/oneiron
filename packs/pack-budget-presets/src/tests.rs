use crate::forms::{BudgetHit, Passed, Said, TellArgs, TellRow, Told, cap_prefix, told_key};
use crate::ladder::{
    Level, Tells, default_levels, levels_in_force, levels_value, percent_used, read_levels, step,
};
use crate::*;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Change, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, Callers, CompiledBody, HookOutcome, HookPoint, Phase, SettingsInForce, WorkTry,
};
use core_store::{Store, WriteHandle};
use proofs_host::{
    decode, frame,
    models::{BodyAlone, Rows, call_of_a_person, encode, id},
};
use proptest::prelude::*;

#[test]
fn the_hook_can_only_enqueue_tells_and_only_the_core_can_tell() {
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::rows::store::Shape;
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let [tell, change, read] = d.verbs.as_slice() else { panic!("three verbs: {:?}", d.verbs) };
    assert_eq!((&tell.name, tell.callers), (&verbs::TELL, Callers::CoreOnly));
    assert_eq!((&change.name, change.callers), (&verbs::LIMITS_CHANGE, Callers::HoldersOfPower));
    assert_eq!((&read.name, read.callers), (&verbs::LIMITS_READ, Callers::HoldersOfPower));

    assert_eq!(d.work.iter().map(|w| &w.name).collect::<Vec<_>>(), [&verbs::TELL]);
    assert_eq!(d.grant_asked.powers.iter().collect::<Vec<_>>(), [&verbs::TELL]);
    assert_eq!(change.power, verbs::LIMITS_CHANGE);
    assert_eq!(change.access, Access::Write { class: REVERSIBLE_WORK, undo: Undo::Unstated });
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
    let mut walked = core_pack_api::FormNames::default();
    crate::forms(&mut walked);
    assert_eq!(walked.against(&d), Ok(6));
}

#[test]
fn no_verb_declares_money_and_no_key_is_risky_or_refuses_work() {
    let d = declaration();
    assert!(d.verbs.iter().all(|v| v.money.is_none() && !v.can_make_money_leave()));
    assert!(d.keys.iter().all(|k| k.set_by.is_normal()));
    assert_eq!(d.effects.len(), 2);
    assert!(d.effects.iter().all(|e| !e.guarded));
}

const SHARES: [u8; 3] = [50, 80, 95];

#[test]
fn the_default_levels_and_their_words_round_trip() {
    let levels = default_levels();
    let key = declaration().keys.into_iter().find(|k| k.name == keys::LEVELS).unwrap();
    assert_eq!(levels_value(&levels), key.default);
    assert_eq!(read_levels(&key.default).unwrap(), levels);
    assert_eq!(levels_in_force(Some(&key.default)), levels);
    assert_eq!(levels.iter().map(|l| l.share).collect::<Vec<_>>(), SHARES);
    let said = levels.iter().map(Level::says).collect::<Vec<_>>();
    assert_eq!(said, [Said::Nothing, Said::Plan, Said::Land]);
    assert_eq!(said.into_iter().map(Said::text).collect::<Vec<_>>(), [None, Some(texts::PLAN), Some(texts::LAND)]);
}

#[test]
fn levels_that_cannot_be_read_are_refused_with_why() {
    let level = |share: i64, tells: &str| {
        Value::Map(
            [
                ("share".to_owned(), Value::Int(share)),
                ("word".to_owned(), Value::Text("w".into())),
                ("tells".to_owned(), Value::Text(tells.into())),
            ]
            .into_iter()
            .collect(),
        )
    };
    assert!(read_levels(&Value::Int(3)).is_err());
    assert!(read_levels(&Value::List(vec![level(101, "agent")])).is_err());
    assert!(read_levels(&Value::List(vec![level(-1, "agent")])).is_err());
    assert!(read_levels(&Value::List(vec![level(60, "everyone")])).is_err());
    assert!(read_levels(&Value::List(vec![level(60, "agent"), level(60, "nobody")])).is_err());
    let read = read_levels(&Value::List(vec![level(90, "agent"), level(10, "nobody")])).unwrap();
    assert_eq!(
        read.iter().map(|l| l.share).collect::<Vec<_>>(),
        [10, 90],
        "lowest first, whatever the order written"
    );
}

fn passed(used: u64) -> Vec<u8> {
    SHARES.into_iter().filter(|&l| u64::from(l) <= used).collect()
}

fn shares(passed: &[Passed]) -> Vec<u8> {
    passed.iter().map(|p| p.share).collect()
}

proptest! {
    #[test]
    fn budget_limits_read_validates_input_frame_and_rejects_malformed_bytes(
        deadline_ms in prop::option::of(any::<u64>()),
        junk in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let budget = body();
        let cx = call_of_a_person(place(), 1, SettingsInForce::default());
        let bench = BodyAlone::new(&budget, cx, Rows::default(), []);
        let read = |bytes: &[u8]| budget.call(&verbs::LIMITS_READ, &bench.cx, &bench.rows, bytes, &bench);
        let empty = ActInput { deadline_ms, ..ActInput::default() }.encode();
        let answer = read(&empty).unwrap();
        let snapshot = decode::<policy::Snapshot>(&answer.output);
        prop_assert_eq!(snapshot, policy::Snapshot::default());

        let amount = ActInput { amount: Some(1), ..ActInput::default() }.encode();
        let trailing = [empty, vec![0]].concat();
        for bytes in [vec![], vec![0xff], amount, trailing] {
            prop_assert_eq!(read(&bytes).unwrap_err().word, words::INPUT_UNREADABLE);
        }
        let bad_args = bench.call(&verbs::LIMITS_READ, junk).unwrap_err();
        prop_assert_eq!(bad_args.word, words::INPUT_UNREADABLE);
    }

    #[test]
    fn the_share_is_the_old_percent_used(used in any::<u64>(), cap in any::<u64>()) {
        let share = percent_used(used, cap);
        if used >= cap {
            prop_assert_eq!(share, 100);
        } else {
            let scaled = u128::from(used) * 100;
            let lower = u128::from(share) * u128::from(cap);
            prop_assert!(share < 100 && (lower..lower + u128::from(cap)).contains(&scaled));
        }
    }

    #[test]
    fn a_level_fires_once(held in any::<u64>(), spent in any::<u64>(), cap in 1u64..1_000_000) {
        let first = step(&default_levels(), held, spent, cap, &[]);
        let again = step(&default_levels(), held, spent, cap, &shares(&first.passed));
        prop_assert!(again.passed.is_empty());
        prop_assert_eq!(again.said, Said::Nothing);
    }

    #[test]
    fn levels_fire_lowest_first_and_the_highest_words_are_given(from in 0u64..=100, to in 0u64..=100) {
        let step = step(&default_levels(), to, 0, 100, &passed(from));
        let expected: Vec<_> = passed(to).into_iter().filter(|&l| u64::from(l) > from).collect();
        let said = match expected.last() {
            Some(95) => Said::Land,
            Some(80) => Said::Plan,
            _ => Said::Nothing,
        };
        prop_assert_eq!(shares(&step.passed), expected);
        prop_assert_eq!(step.said, said);
        for p in step.passed {
            prop_assert_eq!(p.payer_owed, p.share == 95);
            prop_assert_eq!(
                p.agent_told,
                (p.share, said) == (80, Said::Plan) || (p.share, said) == (95, Said::Land)
            );
        }
    }

    #[test]
    fn a_hold_given_back_tells_nothing(high in 50u64..=100, back in 0u64..=100) {
        let low = high.saturating_sub(back);
        let told = shares(&step(&default_levels(), high, 0, 100, &[]).passed);
        prop_assert!(step(&default_levels(), low, 0, 100, &told).passed.is_empty());
        prop_assert!(step(&default_levels(), high, 0, 100, &told).passed.is_empty());
    }

    #[test]
    fn a_changed_cap_tells_the_levels_passed_anew_and_removes_no_mark(
        before in 0u64..=100,
        cap in 101u64..=400,
        after in 0u64..=400,
    ) {
        let mut b = Bench::new();
        b.moment(before, 0, 100);
        let under_the_old_cap = b.marks(100);

        prop_assert_eq!(&under_the_old_cap, &passed(before));
        let (notes, _) = b.moment(after, 0, cap);
        let share = after * 100 / cap;
        prop_assert_eq!(b.marks(cap), passed(share));
        let words = if share >= 95 {
            vec![texts::LAND]
        } else if share >= 80 {
            vec![texts::PLAN]
        } else {
            vec![]
        };
        prop_assert_eq!(notes, words);
        prop_assert_eq!(b.marks(100), under_the_old_cap);
    }
}

const LINE: &[u8] = b"stand-in-line-0001";

fn place() -> Place {
    Place { project: Axis::One(id("project")), ..Place::whole_world(id("world")) }
}

// Real hook -> work frame -> tell -> store. The Gate path runs separately in budget_hit_from_line.
struct Bench {
    store: Store,
    write: WriteHandle,
    body: BudgetBody,
    cx: ActContext,
}

impl Bench {
    fn new() -> Self {
        let (store, write) = Store::open_in_memory();
        let actor = pack_holder(&PACK);
        let at = Moment(1000);
        let settings = declaration().keys.into_iter().map(|k| (k.name, k.default)).collect();
        let cx = ActContext {
            actor,
            for_whom: actor,
            place: place(),
            settings,
            at,
            act: id("hook"),
            scope: ScopeValue::nothing(actor.id, at),
        };
        Self { store, write, body: body(), cx }
    }

    fn apply(&mut self, args: Vec<u8>) -> Result<(Told, Option<Name>), Refusal> {
        self.cx.at.0 += 1;
        self.cx.act = id(&format!("tell-{}", self.cx.at.0));
        self.cx.scope = ScopeValue::nothing(self.cx.actor.id, self.cx.at);
        let core = BodyAlone::new(&self.body, self.cx.clone(), Rows::default(), []);
        let result = self.body.call(&verbs::TELL, &self.cx, &self.store.snapshot(), &frame(args), &core);
        assert!(core.verbs.borrow().is_empty());
        let answer = result?;
        let stamp = Stamp { who: self.cx.actor.id, when: self.cx.at, basis: self.cx.act, machine: id("machine") };
        self.write.apply(Change::from_batch(answer.batch, &stamp)).unwrap();
        Ok((decode(&answer.output), answer.ends_in))
    }

    fn moment(&mut self, held: u64, spent: u64, cap: u64) -> (Vec<String>, Option<Name>) {
        let args = encode(&BudgetHit { line: LINE.to_vec(), period: 1, held, spent, cap });
        let point = HookPoint { verb: HOOK_LEVEL, phase: Phase::After, args, result: None };
        let mut notes = Vec::new();
        let mut word = None;
        for outcome in self.body.hook(&HOOK_LEVEL, &self.cx, &self.store.snapshot(), &point).unwrap() {
            match outcome {
                HookOutcome::AddNote(text) => notes.push(text),
                HookOutcome::Enqueue { verb, input } if verb == verbs::TELL => {
                    let work = work(input);
                    let (told, receipt) = self.apply(work.clone()).unwrap();
                    assert!(told.marks_written > 0);
                    assert_eq!(self.apply(work).unwrap(), (Told::default(), None), "a replay cannot tell twice");
                    word = receipt;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        (notes, word)
    }

    fn marks(&self, cap: u64) -> Vec<u8> {
        self.store
            .snapshot()
            .scan(&kinds::TABLE_TOLD, &cap_prefix(LINE, 1, cap))
            .into_iter()
            .map(|(k, _)| *k.last().unwrap())
            .collect()
    }

    fn mark(&self, share: u8) -> TellRow {
        self.store.snapshot().get(&told_key(LINE, 1, 100, share)).unwrap().read_in_form().unwrap()
    }
}

fn work(bytes: Vec<u8>) -> Vec<u8> {
    encode(&WorkTry { key: b"work".to_vec(), bytes, number: 1, left: None })
}

#[test]
fn holds_of_thirty_thirty_thirty_mark_fifty_and_eighty_and_give_plan_once() {
    let mut b = Bench::new();
    assert_eq!(b.moment(30, 0, 100), (vec![], None));
    assert_eq!(b.moment(60, 0, 100), (vec![], Some(receipts::TOLD)));
    assert_eq!(b.moment(90, 0, 100), (vec![texts::PLAN.to_owned()], Some(receipts::PLAN)));
    assert_eq!(b.marks(100), [50, 80]);
    assert_eq!(b.moment(90, 0, 100), (vec![], None));
}

#[test]
fn one_settle_from_forty_to_ninety_six_gives_land_once_and_writes_every_mark() {
    let mut b = Bench::new();
    assert_eq!(b.moment(40, 0, 100), (vec![], None));
    assert_eq!(b.moment(0, 96, 100), (vec![texts::LAND.to_owned()], Some(receipts::LAND)));
    assert_eq!(b.marks(100), SHARES);
    let (plan, land) = (b.mark(80), b.mark(95));
    assert_eq!((land.agent_told, land.payer_owed), (true, true));
    assert_eq!((plan.agent_told, plan.payer_owed), (false, false));
    assert_eq!(b.moment(0, 96, 100), (vec![], None));
}

#[test]
fn a_telling_with_a_share_over_100_out_of_order_twice_or_too_long_is_refused_and_writes_nothing() {
    let mut b = Bench::new();
    let passed = |shares: &[u8]| {
        shares.iter().map(|&share| Passed { share, agent_told: false, payer_owed: false }).collect::<Vec<_>>()
    };

    let telling = |line: &[u8], shares: &[u8]| {
        encode(&TellArgs { line: line.to_vec(), period: 1, cap: 100, passed: passed(shares), said: Said::Nothing })
    };
    let too_many: Vec<u8> = (0..=101).collect();
    let long_line = [7u8; 257];
    for bytes in [
        telling(LINE, &[101]),
        telling(LINE, &[80, 50]),
        telling(LINE, &[50, 50]),
        telling(LINE, &too_many),
        telling(&long_line, &[50]),
        b"not a telling".to_vec(),
    ] {
        assert_eq!(b.apply(work(bytes)).unwrap_err().word, words::INPUT_UNREADABLE);
    }
    assert!(b.apply(telling(LINE, &[50])).is_err(), "missing WorkTry frame");
    assert!(b.store.snapshot().scan(&kinds::TABLE_TOLD, &[]).is_empty());
}

#[test]
fn an_empty_or_unreadable_list_of_levels_still_tells_at_the_default_last_level() {
    let last = vec![Level::new(95, "land", Tells::AgentAndPayer)];
    assert_eq!(levels_in_force(None), last);
    for slip in [Value::List(vec![]), Value::Int(3), Value::List(vec![Value::Text("eighty".into())])] {
        assert_eq!(levels_in_force(Some(&slip)), last);

        let mut b = Bench::new();
        b.cx.settings.insert(keys::LEVELS, slip);
        assert_eq!(b.moment(90, 0, 100), (vec![], None));
        assert_eq!(b.moment(96, 0, 100).0, [texts::LAND]);
        assert!(b.mark(95).payer_owed);
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 8dc30ffc7ce4c9b5aa076cc8078bb49a7e029c679867c14bdd4aa2e7cfc74a78",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
