//! Which waiting order gets a card next, by what its lane has used of its allowance, which orders run on one card
//! together, and what the read of a waiting order says of both.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_gate::core_body::part_a::setting::{READ, ValueInForce};
use core_pack::words::ROUTE_HALTED;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use core_vault::log::log_place;
use laboratory::*;
use pack_gpu_jobs::forms::{AttemptPhase, DeviceClaim, OrderStands, PassReport, Sharing};
use pack_gpu_jobs::rank::{ALONE, BY_SHARE, FIRST_COME, FIT, RANK_RULE, SHARE_RULE};
use pack_gpu_jobs::{declaration, jobs, keys, ports, words};
use pack_lane_economy::forms::{LaneSeen, Nothing, ProposeArgs, Proposed};
use pack_lane_economy::{keys as lane_keys, verbs as lane_verbs};
use proofs_host::{Steered, Steps, Vault};

/// One machine that serves, with one card of 24,000 MiB.
struct OneCard {
    vault: Vault,
    scope: Scope,
    machine: Id,
}

impl OneCard {
    /// In a vault that has the lane economy beside the pack.
    fn open() -> OneCard {
        let lanes = pack_lane_economy::declaration();
        OneCard::of(vault_with(lanes, pack_lane_economy::body()))
    }

    fn of((mut vault, scope): (Vault, Scope)) -> OneCard {
        serving(&mut vault);
        let machine = vault.this_machine().id;
        scope.tell(machine, |facts| facts.devices = vec![card("card", None)]);
        passes(&mut vault, 1);
        OneCard {
            vault,
            scope,
            machine,
        }
    }

    /// An order at `at` that takes `memory_mib` of the card, alone or beside others. It runs or waits when this ends.
    fn order(&mut self, tag: &str, at: Place, memory_mib: u64, sharing: Sharing) -> Id {
        let mut pinned = pin(tag);
        pinned.request.devices = vec![DeviceClaim {
            kind: Name::new("gpu"),
            count: 1,
            memory_mib,
            features: Vec::new(),
            sharing,
        }];
        let order = order(&mut self.vault, &pinned, at, |_| {});
        passes(&mut self.vault, 2);
        order
    }

    /// The run of the order ends well after so long, and the card goes to whoever is next.
    fn end(&mut self, order: Id, seconds: u64) {
        let key = key_of(&seen(&mut self.vault, order), 1);
        let occupied_ms = seconds * 1_000;
        self.scope
            .end(self.machine, key, words::EXITED, Some(0), occupied_ms);
        passes(&mut self.vault, 2);
    }

    fn runs(&mut self, order: Id) -> bool {
        let attempts = seen(&mut self.vault, order).attempts;
        let last = attempts.last();
        last.is_some_and(|(_, attempt)| attempt.phase == AttemptPhase::Running)
    }

    /// Asserts which of the orders stands behind which, and by which rule.
    #[track_caller]
    fn waits(&mut self, order: Id, behind: Id, rule: Name) {
        self.waits_for(order, behind, rule, None);
    }

    /// The same with the word the lane economy's port ended with, where it gave no answer.
    #[track_caller]
    fn waits_for(&mut self, order: Id, behind: Id, rule: Name, why: Option<Name>) {
        let expected = OrderStands {
            waits_behind: Some(behind),
            rule,
            why,
        };
        assert_eq!(stands(&mut self.vault, order), expected);
        assert!(!self.runs(order));
    }

    /// The same two projects, and in each an order that waits ([`OneCard::both_wait`]).
    fn two_projects_wait(&mut self, allowances: Option<[i64; 2]>) -> [Id; 3] {
        let places = two_projects(&mut self.vault, allowances);
        self.both_wait(places)
    }

    /// An order at each of two places waits for the card, which an order of no lane has: the first since before the
    /// second. At the first place one ran 600 seconds before, and at the second one ran 1,200.
    fn both_wait(&mut self, places: [Place; 2]) -> [Id; 3] {
        for (at, seconds) in places.iter().zip([600, 1_200]) {
            let ran = self.order("ran before", *at, 0, Sharing::Exclusive);
            self.end(ran, seconds);
        }
        let has_it = self.order("has the card", world(), 0, Sharing::Exclusive);
        let [first, later] = places.map(|at| self.order("waits", at, 0, Sharing::Exclusive));
        assert!(self.runs(has_it));
        [has_it, first, later]
    }
}

/// Two projects, and in `allowances` what each may use in a day, where that is set at all.
fn two_projects(vault: &mut Vault, allowances: Option<[i64; 2]>) -> [Place; 2] {
    let places =
        ["one project", "another project"].map(|name| vault.start_project(name, world().world));
    for (at, allowance) in places.iter().zip(allowances.into_iter().flatten()) {
        for (key, value) in [
            (lane_keys::PERIOD, Value::Int(86_400)),
            (lane_keys::ALLOWANCE, Value::Int(allowance)),
            (lane_keys::RUNGS, Value::List(vec![Value::Int(60)])),
        ] {
            set_project(vault, *at, key, value);
        }
    }
    places
}

/// The first lane used 600 of its 1,000 seconds, the second 1,200 of its 100,000: more seconds and the smaller part.
const FAR_AND_NEAR: Option<[i64; 2]> = Some([1_000, 100_000]);

#[test]
fn the_lane_with_the_smaller_used_part_of_its_allowance_is_served_first() {
    let mut one = OneCard::open();
    let [has_it, first, later] = one.two_projects_wait(FAR_AND_NEAR);
    one.waits(later, has_it, ALONE);
    one.waits(first, later, BY_SHARE);
    one.end(has_it, 60);
    assert!(one.runs(later));
    one.waits(first, later, ALONE);
    let why = &seen(&mut one.vault, later).placements[0].1.ranked.why;
    let used = format!("{SHARE_RULE}: its lane has used 1200000 ms of 100000 s; {RANK_RULE}");
    assert!(why.starts_with(&used), "{why}");
}

/// Guards against a pass that a person calls and that serves first come: the Gate lets it name no place but its own.
#[test]
fn a_pass_called_by_hand_serves_the_lanes_by_share_too() {
    let mut one = OneCard::open();
    let [_, first, later] = one.two_projects_wait(FAR_AND_NEAR);
    let _: PassReport = one.vault.owner(jobs::LOOP_PLACE, &(), world());
    one.waits(first, later, BY_SHARE);
}

#[test]
fn two_orders_that_fit_run_together_and_a_third_waits_and_says_why() {
    let mut one = OneCard::open();
    let [first, second, third] =
        ["first", "second", "third"].map(|tag| one.order(tag, world(), 10_000, Sharing::Shared));
    assert!(one.runs(first) && one.runs(second));
    let launches = one.scope.known().launches.clone();
    assert!(launches.iter().all(|launch| launch.devices == ["card"]));
    assert_eq!(launches.len(), 2);
    one.waits(third, second, FIT);
    let state = seen(&mut one.vault, third).state.state;
    assert!(has(&state, words::DEVICE_BUSY), "{state:?}");
    one.end(first, 60);
    assert!(one.runs(second) && one.runs(third));
}

#[test]
fn an_alone_order_waits_for_an_empty_card_then_holds_it() {
    let mut one = OneCard::open();
    let shares = one.order("shares", world(), 4_000, Sharing::Shared);
    let alone = one.order("alone", world(), 4_000, Sharing::Exclusive);
    one.waits(alone, shares, ALONE);
    let meanwhile = one.order("meanwhile", world(), 4_000, Sharing::Shared);
    one.waits(meanwhile, alone, ALONE);
    one.end(shares, 60);
    assert!(one.runs(alone));
    one.waits(meanwhile, alone, ALONE);
    one.end(alone, 60);
    assert!(one.runs(meanwhile));
}

#[test]
fn with_the_setting_on_first_come_the_order_turns_around() {
    let mut one = OneCard::open();
    let first_come = Value::Name(FIRST_COME);
    one.vault.put_setting(keys::RANK_RULE, first_come);
    let [has_it, first, later] = one.two_projects_wait(FAR_AND_NEAR);
    one.waits(first, has_it, ALONE);
    one.waits(later, first, FIRST_COME);
    one.end(has_it, 60);
    assert!(one.runs(first));
    one.waits(later, first, ALONE);
}

#[test]
fn one_lane_with_no_allowance_is_served_as_today() {
    let mut one = OneCard::open();
    let [has_it, first, later] = one.two_projects_wait(None);
    one.waits(first, has_it, ALONE);
    one.waits(later, first, BY_SHARE);
    one.end(has_it, 60);
    assert!(one.runs(first));
    let why = &seen(&mut one.vault, first).placements[0].1.ranked.why;
    assert!(why.starts_with(RANK_RULE), "{why}");
}

#[test]
fn the_rule_is_one_declaration_a_program_reads() {
    let rules = declaration().keys.into_iter();
    let rules: Vec<_> = rules
        .filter(|key| key.name.as_str().starts_with("gpu.rank.rule"))
        .map(|key| (key.name, key.default))
        .collect();
    assert_eq!(rules, [(keys::RANK_RULE, Value::Name(BY_SHARE))]);

    let mut one = OneCard::open();
    let [.., first, later] = one.two_projects_wait(None);
    for word in [BY_SHARE, FIRST_COME] {
        if word != BY_SHARE {
            let value = Value::Name(word.clone());
            one.vault.put_setting(keys::RANK_RULE, value);
            passes(&mut one.vault, 1);
        }
        let read: ValueInForce = one.vault.owner(READ, &keys::RANK_RULE, log_place());
        assert_eq!(read.value, Value::Name(word.clone()));
        one.waits(later, first, word);
    }
}

/// No lane economy; one from before its port, whose new version waits for the Owner; and an answer that does not read.
#[test]
fn with_no_lane_port_every_place_is_served_first_come_and_the_read_says_so() {
    let mut absent = vault(false, None);
    let no_lanes = two_projects(&mut absent.0, None);
    let (older, scope, lanes) = vault_from_before(
        &ports::LANE_SHARE_USED,
        pack_lane_economy::declaration(),
        pack_lane_economy::body(),
        |vault| two_projects(vault, FAR_AND_NEAR),
    );
    for (vault, places) in [(absent, no_lanes), ((older, scope), lanes)] {
        let mut one = OneCard::of(vault);
        let [has_it, first, later] = one.both_wait(places);
        one.waits(first, has_it, ALONE);
        one.waits_for(later, first, FIRST_COME, Some(ROUTE_HALTED));
        one.end(has_it, 60);
        assert!(one.runs(first) && !one.runs(later));
    }

    let steps = Steps::default();
    let steered = Steered::new(pack_lane_economy::body(), steps.clone());
    let mut one = OneCard::of(vault_with(pack_lane_economy::declaration(), steered));
    let [_, first, later] = one.two_projects_wait(FAR_AND_NEAR);
    steps.next(ports::LANE_SHARE_USED, |call| {
        let output = Vec::new();
        Ok(Answer {
            output,
            ..call.answer()?
        })
    });
    passes(&mut one.vault, 1);
    let unread = Some(words::PORT_ANSWER_UNREADABLE);
    one.waits_for(later, first, FIRST_COME, unread);
}

/// The lane's period was minted under an allowance that its Owner has lowered since, a run from before the period
/// reaches into it, and the order that waits lies in a part of the project. The port answers for the period, and under the
/// allowance, that `lane.get` reads back.
#[test]
fn the_lane_ports_answer_agrees_with_the_lane_packs_own_books() {
    let mut one = OneCard::open();
    let [far, lane] = two_projects(&mut one.vault, FAR_AND_NEAR);
    let across = one.order("across", lane, 0, Sharing::Exclusive);
    one.end(across, 86_400);
    one.vault.tick_after(86_400_000);
    let none = ProposeArgs { ceilings: vec![] };
    let _: Proposed = one.vault.owner(lane_verbs::PROPOSE, &none, lane);
    set_project(&mut one.vault, lane, lane_keys::ALLOWANCE, Value::Int(500));
    let part = Place {
        facet: Axis::One(id("a part")),
        ..lane
    };
    let [has_it, _, later] = one.both_wait([far, part]);
    one.end(has_it, 60);

    let books: LaneSeen = one.vault.owner(lane_verbs::GET, &Nothing {}, lane);
    let period = books.period.expect("the lane has minted one").row;
    let started = seen(&mut one.vault, across).attempts[0].1.started_at;
    let used = started.0 + 86_400_000 - period.start.0 + 1_200_000;
    let allowance = period.division.policy.allowance_secs;
    let why = &seen(&mut one.vault, later).placements[0].1.ranked.why;
    let agreed = format!("{SHARE_RULE}: its lane has used {used} ms of {allowance} s; {RANK_RULE}");
    assert!(why.starts_with(&agreed), "{why}");
}
