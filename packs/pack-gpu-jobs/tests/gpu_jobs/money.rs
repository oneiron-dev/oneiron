//! Money leaving and data with no copy: the rent and the let-go of a box, against a real line of the vault.

use crate::laboratory::*;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::types::CallAnswer;
use core_line::LineId;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

proptest::proptest! {
    #[test]
    fn each_signal_is_due_once_as_the_run_passes_it(limit in 1..=u64::MAX) {
        use pack_gpu_jobs::step::{Due::{Checkpoint, Stop, Warning}, due};

        for maximum in [1, 1_000, u64::MAX, limit] {
            let start = Moment(1_000.min(u64::MAX - maximum));
            let at = |percent: u128| {
                let elapsed = (u128::from(maximum) * percent).div_ceil(100);
                Moment(start.0 + elapsed as u64)
            };

            // Checkpoints sharing a millisecond coalesce to the highest one.
            let mut signals = std::collections::BTreeMap::new();
            for percent in [50u8, 80, 95] {
                signals.insert(at(percent.into()), vec![Checkpoint(percent)]);
            }
            signals.get_mut(&at(95)).unwrap().push(Warning);
            signals.entry(at(100)).or_default().push(Stop);

            let mut last = start;
            for (now, expected) in signals {
                let before = Moment(now.0 - 1);
                assert!(due(start, maximum, last, before).is_empty());
                assert_eq!(due(start, maximum, before, now), expected);
                last = now;
            }
            assert_eq!(due(start, maximum, start, last), [Checkpoint(95), Warning, Stop]);
            assert_eq!(due(start, maximum, last, last), [Stop]);
            assert_eq!(due(start, maximum, last, start), [Stop]);
            assert_eq!(due(start, 0, start, start), [Stop]);
        }
    }
}

/// The provider's quote of a box for one attempt of 600 s: that, the time its output is kept, its start, its end and
/// the rounding, in seconds at the rate.
const AMOUNT: u64 = 43_891 * RATE;

struct Renting {
    v: Vault,
    scope: Scope,
    line: LineId,
    order: Id,
}

fn renting(cap: u64, asks: Option<&str>) -> Renting {
    let (mut v, scope) = vault(true, asks);
    let line = rent::line(&mut v, world(), cap as i64);
    rent::accounts(&mut v, &[line], &[id("account")]);
    let order = order(&mut v, &pin("rents"), world(), |o| {
        (o.rent_from, o.cutoff_ms) = (Some(line.0), Some(600_000));
    });
    Renting {
        v,
        scope,
        line,
        order,
    }
}

impl Renting {
    fn args(&self) -> RentArgs {
        rent::first(self.order, id("account"), "", "")
    }

    fn rent(&mut self, amount: u64) -> CallAnswer {
        let told = rent::payment(&self.args(), self.line, amount);
        self.v.owner_frame(verbs::BOX_RENT, told, world())
    }

    fn rented(&mut self) -> BoxOutcome {
        decode(&done(self.rent(AMOUNT), &verbs::BOX_RENT).0)
    }

    fn counted(&mut self) -> (u64, u64) {
        let read = Name::new("line.read");
        let seen: LineSeen = self.v.owner(read, &self.line, core_vault::log::log_place());
        (seen.held, seen.spent)
    }

    fn row(&mut self) -> (BoxRow, Id, usize) {
        let rows = self.v.rows_and_reopen();
        let row = &rows
            .iter()
            .find(|(key, _)| key.table == kinds::BOX)
            .unwrap()
            .1;
        let marks = rows.iter().filter(|(key, _)| key.table == kinds::BOX_DOWN);
        (row.read_in_form().unwrap(), row.version(), marks.count())
    }

    fn state(&mut self) -> (BoxState, u32) {
        let row = self.row().0;
        (row.state, row.downs)
    }

    fn downs(&self) -> Vec<RentDown> {
        self.scope.rental(|one| one.downs.clone())
    }

    fn sweep(&mut self, resource: &str) -> Vec<UnknownBoxSeen> {
        let key_label = self.scope.rental(|one| key_label(one.up.key));
        let status = "RUNNING".into();
        let boxes = vec![ReportedBox {
            resource: resource.into(),
            key_label,
            status,
        }];
        let (account, whole) = (id("account"), true);
        self.scope.known().sweep = Some(RentReport {
            account,
            whole,
            boxes,
        });
        passes(&mut self.v, 2);
        self.v.owner(verbs::UNKNOWN_BOX_LIST, &(), world())
    }
}

#[test]
fn a_line_whose_cap_is_zero_rents_nothing_and_after_the_cap_is_raised_the_amount_is_counted_and_one_box_is_asked_with_an_end()
 {
    let mut r = renting(0, None);
    assert!(refused(r.rent(AMOUNT)).word.as_str().starts_with("line."));
    let cap = Value::Int(2_000_000);
    r.v.put_setting_at(core_line::KEY_CAP, core_line::cap_place(&r.line), cap);
    let quote: BoxQuote = r.v.owner(verbs::BOX_QUOTE, &r.args(), world());
    assert_eq!(quote.amount, AMOUNT);
    assert_eq!(refused(r.rent(1_000_000)).word, words::AMOUNT_NOT_THE_QUOTE);
    assert_eq!(refused(r.rent(AMOUNT - 1)).word, words::QUOTE_SHORT);
    assert!(r.scope.known().boxes.is_empty() && r.counted() == (0, 0));
    let rented = r.rented();
    assert_eq!(
        (&rented.state, r.counted()),
        (&BoxState::Asked, (0, AMOUNT))
    );
    let up = r.scope.rental(|one| one.up.clone());
    assert_eq!(
        (up.ends_at, up.class.as_str()),
        (rented.ends_at, "one-card")
    );
    assert_eq!(up.terms.unwrap().rate, RATE);
    let row = r.row().0;
    assert_eq!((row.quote, row.line), (AMOUNT, r.line.0));
    let let_go = BoxRef {
        box_id: rented.box_id,
    };
    let kept = refused(r.v.owner_answer(verbs::BOX_LET_GO, &let_go, world()));
    assert_eq!(kept.word, words::OUTPUTS_NOT_HELD);
    assert!(r.downs().is_empty());
}

/// A create the core could not confirm may have made a box: it is not written gone, nothing is sent on a doubt, and
/// once the provider shows the box, at a look-up or in its sweep, the let-go it is owed leaves once.
#[test]
fn a_create_told_not_confirmed_is_not_written_gone_and_a_look_up_that_finds_the_box_makes_it_up_and_an_owed_let_go_goes_out_once()
 {
    for written_off in [false, true] {
        let mut r = renting(AMOUNT, None);
        let box_id = r.rented().box_id;
        r.scope.rental(|one| {
            let told = one.told.as_mut().unwrap();
            (told.sent, told.not_confirmed) = (false, true);
        });
        let ends_at = r.row().0.ends_at;
        if written_off {
            r.v.tick_after(3_600_000);
            let ask = BoxRef { box_id };
            let written = r.v.owner_answer(verbs::BOX_WRITE_OFF, &ask, world());
            r.v.done_or_confirmed(written, &verbs::BOX_WRITE_OFF);
        } else {
            r.v.tick_after(ends_at.0);
        }
        passes(&mut r.v, 3);
        let row = r.row().0;
        let state = if written_off {
            BoxState::Lost
        } else {
            BoxState::CreateNotKnown
        };
        assert_eq!(
            (row.state, row.up_told, row.let_go_owed),
            (state, None, true)
        );
        assert!(r.downs().is_empty());
        if written_off {
            assert!(
                r.sweep("box-2").is_empty(),
                "a box that is owed a let-go is no unknown one"
            );
        } else {
            r.scope.rental(|one| one.state = rent::up("box-2", None));
        }
        passes(&mut r.v, 5);
        let [down] = &r.downs()[..] else { panic!() };
        assert_eq!(
            (down.up_told, down.resource.as_deref()),
            (Some(true), Some("box-2"))
        );
        let row = r.row().0;
        assert_eq!((row.state, row.let_go_owed), (BoxState::Gone, false));
        // Shown once more it stands past its gone row: the Owner is shown it, and his verb lets it go.
        let [shown] = &r.sweep("box-2")[..] else {
            panic!()
        };
        let ask = BoxRef {
            box_id: shown.unknown,
        };
        let let_go = r.v.owner_answer(verbs::UNKNOWN_BOX_LET_GO, &ask, world());
        r.v.done_or_confirmed(let_go, &verbs::UNKNOWN_BOX_LET_GO);
        assert_eq!(r.downs().len(), 2);
    }
}

fn to_let_go(asks: Option<&str>, wait: i64) -> Renting {
    let mut r = renting(AMOUNT, asks);
    r.rented();
    r.scope.rental(|one| one.state = rent::up("box-1", None));
    passes(&mut r.v, 2);
    assert_eq!(r.state(), (BoxState::Up, 0));
    cancel(&mut r.v, r.order);
    r.v.put_setting(keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(wait));
    r
}

#[test]
fn a_box_whose_delete_the_provider_refused_and_still_shows_up_is_asked_to_go_again_after_the_wait_and_not_before_and_gone_settles_it()
 {
    let mut r = to_let_go(None, 100_000);
    let word = words::NO_SCOPE;
    r.scope
        .rental(|one| one.down_answers.push_back(RentState::Refused { word }));
    passes(&mut r.v, 1);
    assert_eq!((r.state(), r.downs().len()), ((BoxState::LettingGo, 1), 1));
    passes(&mut r.v, 3);
    assert_eq!(r.downs().len(), 1);
    passes(&mut r.v, 1);
    assert_eq!((r.state(), r.downs().len()), ((BoxState::Gone, 2), 2));
}

/// A request to take a box down that waits for the Owner's yes stands as ONE ask, beside a box row it does not
/// touch: a changed row would end the request at his yes. The term of the box is read meanwhile.
#[test]
fn a_down_held_for_an_ask_stands_as_one_ask_for_its_box_through_four_passes_of_its_marks_wait_and_the_owners_yes_sends_it_once()
 {
    let mut r = to_let_go(Some("down"), 200_000);
    let before = r.v.open_asks().len();
    let (_, version, _) = r.row();
    for _ in 0..5 {
        passes(&mut r.v, 1);
        let term = (true, 2, Moment(r.v.now() + 400_000));
        r.scope.rental(|one| one.term = Some(term));
        assert_eq!((r.v.open_asks().len() - before, r.downs().len()), (1, 0));
        let (_, now, marks) = r.row();
        assert_eq!((now, marks), (version, 1));
    }
    let (_, no) = r.v.confirm_every_open_ask();
    assert!(no.is_empty() && r.downs().len() == 1, "{no:?}");
    passes(&mut r.v, 2);
    let (row, _, marks) = r.row();
    assert_eq!((row.state, marks), (BoxState::Gone, 0));
    assert_eq!((r.v.open_asks().len(), r.downs().len()), (0, 1));
}

// Guards: a second rent for one attempt must not spend for a second box.
#[test]
fn a_second_rent_for_the_same_attempt_is_refused() {
    let mut r = renting(2_000_000, None);
    let _rented = r.rented();
    assert_eq!(
        refused(r.rent(AMOUNT)).word,
        words::BOX_STANDS,
        "one attempt, one box"
    );
    assert_eq!(
        r.scope.known().boxes.len(),
        1,
        "the provider was asked for one box"
    );
    assert_eq!(
        r.counted(),
        (0, AMOUNT),
        "and the line counts one amount, not two"
    );
}

// Guards against charging a line the order never assigned to its rent.
#[test]
fn a_rent_takes_its_money_only_from_the_line_the_order_named() {
    let mut r = renting(AMOUNT, None);
    let other = rent::line(&mut r.v, world(), AMOUNT as i64);
    rent::accounts(&mut r.v, &[r.line, other], &[id("account")]);
    let told = rent::payment(&r.args(), other, AMOUNT);
    let refusal = refused(r.v.owner_frame(verbs::BOX_RENT, told, world()));
    assert_eq!(refusal.word, words::NOT_THE_ORDERS_LINE, "{refusal:?}");
    assert!(r.scope.known().boxes.is_empty(), "no box was asked for");
    assert_eq!(r.counted(), (0, 0), "the named line counted nothing");
    let seen: LineSeen =
        r.v.owner(Name::new("line.read"), &other, core_vault::log::log_place());
    assert_eq!(
        (seen.held, seen.spent),
        (0, 0),
        "the other line counted nothing"
    );
}

// Guards against another provider's word settling whether a box was made.
#[test]
fn the_word_on_a_create_is_heard_only_from_the_boxs_own_provider() {
    use core_pack_api::decls::grant::{Holder, pack_holder};
    use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
    let box_id = id("a box");
    let row = BoxRow {
        provider: STAND_IN,
        account: id("account"),
        line: id("line"),
        order: id("order"),
        n: 1,
        state: BoxState::Asked,
        resource: None,
        machine: None,
        ends_at: Moment(1_000_000),
        keep_until: None,
        rate: RATE,
        quote: RATE,
        hold: None,
        up_told: None,
        let_go_owed: false,
        rented_at: None,
        downs: 0,
        down_at: None,
    };
    let key = RowKey::by_id(kinds::BOX, box_id);
    let mut rows = Rows::new([]);
    rows.apply(Batch::new().put(Draft::in_form(key.clone(), kinds::BOX, world(), &row).unwrap()))
        .unwrap();
    let told = UpTold {
        key: box_id,
        sent: true,
        word: String::new(),
        not_confirmed: false,
    };
    for actor in [
        pack_holder(&Name::new("another-provider")),
        Holder::person(id("a person")),
    ] {
        let refusal = rows
            .call(actor, world(), verbs::BOX_UP_TOLD, &told)
            .unwrap_err();
        assert_eq!(refusal.word, words::NO_SUCH_BOX, "{refusal:?}");
        let now: BoxRow = rows
            .store
            .snapshot()
            .get(&key)
            .unwrap()
            .read_in_form()
            .unwrap();
        assert_eq!(now.up_told, None, "the word was not written on the box");
    }
    let answer = rows
        .call(pack_holder(&STAND_IN), world(), verbs::BOX_UP_TOLD, &told)
        .unwrap();
    rows.apply(answer.batch).unwrap();
    let now: BoxRow = rows
        .store
        .snapshot()
        .get(&key)
        .unwrap()
        .read_in_form()
        .unwrap();
    assert_eq!(
        now.up_told,
        Some(true),
        "the box's own provider in its own act is heard"
    );
}
