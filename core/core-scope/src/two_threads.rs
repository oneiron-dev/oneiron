//! Two private threads of one room at one place: each is judged by its own audience, found by its
//! own id, in the values a reader's scope is made from and in the fold of the signed acts.

use crate::acts::{RosterActs, Rosters};
use crate::audience::{Shown, judge_audience};
use crate::log::History;
use crate::reader::{Proved, reader_scope};
use crate::roles::RoomRoles;
use crate::room::{Changed, RoomRoster};
use crate::test_values::{human, id, person};
use crate::thread::{PrivateThread, ThreadSight, sights_in_thread};
use crate::{Axis, Moment, Place, ScopeValueRules, VaultStanding, level, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::act::{ActParts, FoldRule, ParentRef, VaultRef};
use std::collections::BTreeSet;

fn world() -> Place {
    Place::whole_world(id("world"))
}
/// The one place both threads sit at: it shares nothing with the room's.
fn shared() -> Place {
    Place { relationship: Axis::One(id("the threads' place")), ..world() }
}

/// A room of three, made by the first, and its change that adds each of the other two.
pub(crate) fn room_of_three() -> (Changed<RoomRoster>, Changed<RoomRoster>, Changed<RoomRoster>) {
    let made = RoomRoster::make_at(Place { relationship: Axis::One(id("the room's place")), ..world() }, RoomRoles::shipped(), &human(id("first")), Moment(1)).unwrap();
    let second = made.roster.add(&human(id("first")), id("second"), History::Full, None, Moment(2)).unwrap();
    let third = second.roster.add(&human(id("first")), id("third"), History::Full, None, Moment(3)).unwrap();
    (made, second, third)
}

/// The start of a thread by the first, in the room, at the shared place, and the add of `other`.
pub(crate) fn thread_with(room: &RoomRoster, started: u64, other: &str) -> (Changed<PrivateThread>, Changed<PrivateThread>) {
    let start = PrivateThread::start_in(room, shared(), &human(id("first")), VaultStanding::Other, Moment(started)).unwrap();
    let add = start.roster.add_by(&human(id("first")), VaultStanding::Other, id(other), History::Full, Moment(6)).unwrap();
    (start, add)
}

/// Two private threads of one room sit at one place and hold different people. Each audience is
/// found by its thread's id and by nothing else, and nobody is a reader of a thread they are not
/// in: a sight names its thread, and gives nothing where another thread is asked for. SC3: a
/// read in a private thread is admitted under that thread's audience as it is now, and no other's.
#[test]
fn two_threads_of_one_room_with_different_rosters_never_share_a_reader() {
    let room = room_of_three().2.roster;
    let (a, b) = (thread_with(&room, 4, "second").1.roster, thread_with(&room, 5, "third").1.roster);
    assert!(a.thread() != b.thread() && a.place() == b.place() && a.roster().members != b.roster().members);
    // The audience of a thread is read by the thread's id; the other thread's row is refused there.
    assert_eq!(PrivateThread::of_thread(&a.thread(), &a.to_bytes()).unwrap().roster(), a.roster());
    assert_eq!(PrivateThread::of_thread(&a.thread(), &b.to_bytes()).unwrap_err().word, words::OTHER_ROSTER);

    let row = Shown { row: id("a row written in a thread"), place: shared(), written: Moment(7), level: level::RESTRICTED };
    let value_in = |who: &str, thread: &PrivateThread| {
        let of_every_thread: Vec<ThreadSight> = [&a, &b].iter().flat_map(|t| t.thread_sights_of(&id(who))).collect();
        reader_scope(id(who), Moment(8), Proved::Sights(&sights_in_thread(&of_every_thread, &thread.thread())))
    };
    for (who, in_a, in_b) in [("first", true, true), ("second", true, false), ("third", false, true), ("nobody of the room", false, false)] {
        let sees = |thread| value_in(who, thread).admits(&row.place, row.written, row.level);
        assert_eq!((sees(&a), sees(&b)), (in_a, in_b), "{who}");
    }
    // The audience rule at a thread, with every reader's scope for that thread, passes its own roster.
    let values_in = |thread| ["first", "second", "third"].map(|who| value_in(who, thread)).to_vec();
    let readers: BTreeSet<Id> = judge_audience(&[row], &a.roster(), &[], &values_in(&a), Moment(8)).unwrap().readers.into_iter().collect();
    assert_eq!(readers, BTreeSet::from([id("first"), id("second")]));
    // The fault that was: a showing in one thread judged by the other thread's roster. It is
    // refused, and names the one reader the two rosters do not share.
    let by_the_other_roster = judge_audience(&[row], &a.roster(), &[], &values_in(&b), Moment(8)).unwrap_err();
    assert_eq!(by_the_other_roster.unseen.iter().map(|u| u.reader).collect::<Vec<_>>(), vec![id("second")]);
}

/// F08 of the batch read of M1: the value the Gate's reader is made from keeps every thread's own id. At a place
/// two threads share, a row may be of either, so only someone both threads show it to reads there; the showing's
/// roster holds everyone of both. A thread alone at its place is read and shown by its own roster.
#[test]
fn a_reader_made_from_every_thread_reads_at_a_shared_place_only_what_both_threads_show_them() {
    use crate::thread::{destination_at, sights_of_every_thread};
    let room = room_of_three().2.roster;
    let (a, b) = (thread_with(&room, 4, "second").1.roster, thread_with(&room, 5, "third").1.roster);
    let alone_at = Place { relationship: Axis::One(id("a place of its own")), ..world() };
    let alone = PrivateThread::start_in(&room, alone_at, &human(id("first")), VaultStanding::Other, Moment(4)).unwrap().roster;
    let alone = alone.add_by(&human(id("first")), VaultStanding::Other, id("second"), History::Full, Moment(6)).unwrap().roster;
    let threads = [a.clone(), b.clone(), alone.clone()];
    let sees = |who: &str, place: &Place| reader_scope(id(who), Moment(8), Proved::Sights(&sights_of_every_thread(&threads, &id(who)))).admits(place, Moment(7), level::RESTRICTED);
    for (who, at_shared, at_alone) in [("first", true, true), ("second", false, true), ("third", false, false), ("nobody of the room", false, false)] {
        assert_eq!((sees(who, &shared()), sees(who, &alone_at)), (at_shared, at_alone), "{who}");
    }
    assert_eq!(destination_at(&threads, &alone_at), Some(alone.roster()));
    let both = destination_at(&threads, &shared()).unwrap();
    assert!(both.of != a.thread() && both.of != b.thread());
    assert_eq!(both.members.iter().map(|m| m.who).collect::<BTreeSet<Id>>(), BTreeSet::from([id("first"), id("second"), id("third")]));
    assert_eq!(destination_at(&threads, &world()), None);
}

/// The act number `seq` of the one key of `by`. The acts of this file are one chain: each is
/// written after the one before it, so a key's numbers rise along its own ancestry.
pub(crate) fn act(seq: u8, by: &str, (kind, payload): (Name, Vec<u8>), parents: &[&ActParts]) -> ActParts {
    let id = Id::of(Purpose::new("test.scope.two_threads"), &[by.as_bytes(), &[seq], &payload]);
    let signer = self::id(&format!("a key of {by}"));
    ActParts { id, vault: Some(VaultRef(self::id("vault"))), kind, signer, seq: u64::from(seq), parents: parents.iter().map(|p| ParentRef(p.id)).collect(), at: Moment(u64::from(seq)), payload }
}
/// In the fold of the signed acts two threads at one place are two rosters, each under its own
/// id, and the fold refuses a second roster bound to the id of a thread it holds. SC18: the fold
/// judges the mover at the roster before it changes anything, so a refused act leaves every
/// roster as it was.
#[test]
fn the_fold_holds_one_roster_for_each_thread_and_refuses_a_second_bound_to_the_same_thread() {
    let (made, second, third) = room_of_three();
    let ((start_a, add_a), (start_b, add_b)) = (thread_with(&third.roster, 4, "second"), thread_with(&third.roster, 5, "third"));
    let (thread_a, thread_b) = (start_a.roster.thread(), start_b.roster.thread());
    let r1 = act(1, "first", made.as_act(), &[]);
    let r2 = act(2, "first", second.as_act(), &[&r1]);
    let r3 = act(3, "first", third.as_act(), &[&r2]);
    // The acts of the two threads lie between each other: the fold finds what each line knew
    // through the acts of the other thread.
    let a1 = act(4, "first", start_a.as_act(), &[&r3]);
    let b1 = act(5, "first", start_b.as_act(), &[&a1]);
    let a2 = act(6, "first", add_a.as_act(), &[&b1]);
    let b2 = act(7, "first", add_b.as_act(), &[&a2]);
    let mut part = Rosters::default();
    for a in [&r1, &r2, &r3, &a1, &b1, &a2, &b2] {
        RosterActs.fold_act(&mut part, a, &person(id("first"))).unwrap();
    }
    assert_eq!(part.threads.keys().copied().collect::<BTreeSet<Id>>(), BTreeSet::from([thread_a, thread_b]));
    assert_eq!((&part.threads[&thread_a], &part.threads[&thread_b]), (&add_a.roster, &add_b.roster), "each thread's roster is found under its own id");

    // A second roster under the first thread's id: at another place, and with another starter
    // who is in the room. A thread's id is the fingerprint of its start, so neither is that thread.
    let before = part.clone();
    let room = made.roster.room();
    let elsewhere = Place { relationship: Axis::One(id("another place")), ..world() };
    let at_another_place = PrivateThread::start(thread_a, room, elsewhere, &human(id("first")), Moment(4)).unwrap();
    let by_another_starter = PrivateThread::start(thread_a, room, shared(), &human(id("third")), Moment(4)).unwrap();
    for (seq, by, second_roster) in [(8, "first", at_another_place), (1, "third", by_another_starter)] {
        let refused = RosterActs.fold_act(&mut part, &act(seq, by, second_roster.as_act(), &[&b2]), &person(id(by)));
        assert_eq!(refused.unwrap_err().word, words::LOG_LINE_ALTERED, "{by}");
    }
    assert_eq!(part, before);
}

/// SC28, as the new design holds it: a named exception lifts only the restriction it names. The
/// one such exception Scope gives is the release of a private thread's five facts to the vault's
/// Owner and Admins (design chapter 6, "The releases: a closed list"). It shows them the facts
/// of that thread and gives no sight of it: the thread's rows stay judged by its audience.
#[test]
fn the_release_of_a_threads_five_facts_gives_no_sight_of_its_rows() {
    let thread = thread_with(&room_of_three().2.roster, 4, "second").1.roster;
    let admin = id("an Admin of the vault who is not in the thread");
    assert_eq!(thread.facts(VaultStanding::Admin).map(|f| (f.thread, f.members)), Some((thread.thread(), 2)));
    assert!(thread.thread_sights_of(&admin).is_empty() && thread.sights_of(&admin).is_empty());
}
