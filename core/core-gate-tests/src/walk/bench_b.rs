use super::super::bench::*;
use crate::Gate;
use super::super::item_05_memory::put;
use crate::laboratory::stated_record as record;
use crate::core_body::part_b::machine::{MachineArgs, ResidenceArgs, ShowLinkArgs};
use crate::open::Start;
use crate::receive::{Exchanged, exchange_until_quiet};
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_rows::store::RowKey;

pub(crate) struct Joined {
    pub gate: Gate,
    pub _folders: Folders,
}

pub(crate) fn joining_copy(t: crate::Times) -> Joined {
    let folders = Folders::new();
    let gate = opened(open_in(&folders, Start::Joining, t));
    Joined { gate, _folders: folders }
}

pub(crate) fn pair_through_the_entries(a: &mut Gate, b: &mut Gate, answer: Option<LinkAnswer>, reach: Reach, t: u64) -> MachineId {
    let me = owner(a);
    let link = ShowLinkArgs { reach, answer, temporary: None };
    let offer: ChallengeBoundPin = done_as(call(a, me, &format!("show link {t}"), "machine.show_link", &link, vault_place(), at(t)));
    let reply = b.answer_pairing(&offer, at(t + 1)).unwrap_or_else(|r| panic!("B's Gate answers the pin: {r}"));
    done_as(call(a, me, &format!("redeem {t}"), "machine.redeem", &reply, vault_place(), at(t + 2)))
}

/// The link's answer "yours, the first person's".
pub(crate) fn yours(a: &Gate) -> Option<LinkAnswer> {
    Some(LinkAnswer { owner: first_person(a), class: MachineClass::Yours })
}

pub(crate) fn set_residence(a: &mut Gate, m: MachineId, level: ResidenceLevel, t: u64) -> crate::CallAnswer {
    let me = owner(a);
    call(a, me, &format!("residence {t}"), "machine.set_residence", &ResidenceArgs { machine: m, level }, vault_place(), at(t))
}

pub(crate) fn pick_home(a: &mut Gate, m: MachineId, t: u64) -> crate::CallAnswer {
    let me = owner(a);
    call(a, me, &format!("home {t}"), "machine.pick_home", &MachineArgs { machine: m }, vault_place(), at(t))
}

/// A record the Owner keeps at the home world (a row of content: a shallow copy is sent none).
pub(crate) fn keep_record(a: &mut Gate, text: &str, t: u64) -> RowKey {
    let input = record(text, &format!("walk record {t}"));
    put(a, &format!("record {t}"), &input, home(), at(t))
}

/// Rounds of the base host's one driver until both copies rest.
pub(crate) fn in_step(a: &mut Gate, b: &mut Gate, t: u64) -> Exchanged {
    let done = exchange_until_quiet(a, b, at(t), 8);
    let refused: Vec<String> =
        done.reports.iter().flat_map(|(x, y)| x.refused.iter().chain(&y.refused)).map(|r| format!("{}: {}", r.word, r.why)).collect();
    assert!(done.quiet, "the copies come to rest: {refused:?}");
    assert!(refused.is_empty(), "nothing either sends is refused: {refused:?}");
    done
}

/// A of start A, B paired on the Owner's yes with a Grant on the whole vault and set to hold a
/// full copy, and the two in step.
pub(crate) fn two_machines_in_step(f: &Folders) -> (Gate, Joined, MachineId) {
    let mut a = start_a(f);
    let mut b = joining_copy(at(2_900));
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    in_step(&mut a, &mut b.gate, 3_200);
    (a, b, m)
}
