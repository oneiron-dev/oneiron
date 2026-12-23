//! Money leaving and data with no copy: the rent and the let-go of a box, against a real line of the vault.

use crate::laboratory::*;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::types::CallAnswer;
use core_line::{LineId, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

/// The provider's quote of a box for one attempt of 600 s: that, the time its output is kept, its start, its end and
/// the rounding, in seconds at the rate.
const AMOUNT: u64 = 43_891 * RATE;

/// A vault with a provider of boxes, the Owner's cash line with this cap, and an order that may rent from it.
struct Renting {
    v: Vault,
    scope: Scope,
    line: LineId,
    order: Id,
}

fn renting(cap: u64, asks: Option<&str>) -> Renting {
    let (mut v, scope) = vault(true, asks);
    let owner = v.owner_person();
    let unit = Unit::new(UnitClass::Cash, UNIT_OF_PAYER);
    let line = v.open_line_with_cap(owner, unit, world(), cap as i64);
    let account = format!("{STAND_IN}/{}", id("account").to_hex());
    let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
    v.put_setting(keys::RENT_ACCOUNTS, Value::Map([(account, lines)].into()));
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
        RentArgs {
            order: self.order,
            n: 1,
            provider: STAND_IN,
            account: id("account"),
            class: String::new(),
            region: String::new(),
        }
    }

    fn rent(&mut self, amount: u64) -> CallAnswer {
        let told = ActInput {
            payer: Some(self.line.0),
            amount: Some(amount),
            ..frame(bytes(&self.args()))
        };
        self.v.owner_frame(verbs::BOX_RENT, told, world())
    }

    fn rented(&mut self) -> BoxOutcome {
        decode(&done(self.rent(AMOUNT), &verbs::BOX_RENT).0)
    }

    /// What the line counts as held and as spent.
    fn counted(&mut self) -> (u64, u64) {
        let read = Name::new("line.read");
        let seen: LineSeen = self.v.owner(read, &self.line, core_vault::log::log_place());
        (seen.held, seen.spent)
    }

    /// The one box as its row stands, with the row's version and the marks of held requests to take it down.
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

    fn known<T>(&self, change: impl FnOnce(&mut Rented) -> T) -> T {
        change(self.scope.known().boxes.values_mut().next().unwrap())
    }

    fn shows_up(&self, resource: &str) {
        let resource = resource.into();
        let (rate, machine) = (RATE, None);
        self.known(|one| {
            one.state = RentState::Up {
                resource,
                rate,
                machine,
            }
        });
    }

    /// The requests to take the box down that reached the provider.
    fn downs(&self) -> Vec<RentDown> {
        self.known(|one| one.downs.clone())
    }

    /// The provider's sweep shows its box under this name; the boxes the Owner is then told he does not know.
    fn sweep(&mut self, resource: &str) -> Vec<UnknownBoxSeen> {
        let key_label = self.known(|one| key_label(one.up.key));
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

/// A rent carries the provider's quote and no other amount, within the line's cap, and leaves once with the end the
/// provider must enforce; a box whose output is not held is not let go.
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
    let up = r.known(|one| one.up.clone());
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
        r.known(|one| {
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
            r.shows_up("box-2");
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

/// A box that is up and whose order closed: its let-go is due at the next pass, and again after `wait` ms.
fn to_let_go(asks: Option<&str>, wait: i64) -> Renting {
    let mut r = renting(AMOUNT, asks);
    r.rented();
    r.shows_up("box-1");
    passes(&mut r.v, 2);
    assert_eq!(r.state(), (BoxState::Up, 0));
    cancel(&mut r.v, r.order);
    r.v.put_setting(keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(wait));
    r
}

/// A delete the provider refused, or whose box it still shows, is asked again after the wait and not before.
#[test]
fn a_box_whose_delete_the_provider_refused_and_still_shows_up_is_asked_to_go_again_after_the_wait_and_not_before_and_gone_settles_it()
 {
    let mut r = to_let_go(None, 100_000);
    let word = words::NO_SCOPE;
    r.known(|one| one.down_answers.push_back(RentState::Refused { word }));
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
        r.known(|one| one.term = Some(term));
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
    let owner = r.v.owner_person();
    let unit = Unit::new(UnitClass::Cash, UNIT_OF_PAYER);
    let other = r.v.open_line_with_cap(owner, unit, world(), AMOUNT as i64);
    // The account is named for both lines: only the order's own word decides which one may pay for it.
    let account = format!("{STAND_IN}/{}", id("account").to_hex());
    let lines = Value::List(vec![
        Value::Text(r.line.0.to_hex()),
        Value::Text(other.0.to_hex()),
    ]);
    r.v.put_setting(keys::RENT_ACCOUNTS, Value::Map([(account, lines)].into()));
    let told = ActInput {
        payer: Some(other.0),
        amount: Some(AMOUNT),
        ..frame(bytes(&r.args()))
    };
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
