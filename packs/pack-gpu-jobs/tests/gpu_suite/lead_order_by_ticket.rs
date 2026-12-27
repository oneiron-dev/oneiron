//! `gpu.order.for_ticket`: the lead reads when their ticket was authorised and which order it became, and nobody else
//! learns that the ticket is there.

#[path = "../laboratory/mod.rs"]
mod laboratory;
#[path = "../laboratory/seats.rs"]
mod seats;

use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, pack_holder, roles};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Batch, Draft};
use laboratory::{Before, Rows, bytes, frame, id, world};
use pack_gpu_jobs::forms::{BoundOrder, OrderRef, TicketSeen};
use pack_gpu_jobs::{self as gpu, kinds, verbs, words};
use proofs_host::{LetIn, decode, done, refused};
use seats::*;
use std::sync::Arc;

fn may_read(s: &mut Seats, who: Holder) {
    s.v.give(who, None, &[verbs::ORDER_FOR_TICKET], Reach::Vault);
}

fn told(s: &mut Seats, who: LetIn, job: &Job) -> TicketSeen {
    let ticket = job.ticket.ticket;
    let told =
        s.v.call_as(&who.key, verbs::ORDER_FOR_TICKET, &ticket, place());
    let (out, receipt) = done(told, &verbs::ORDER_FOR_TICKET);
    assert!(receipt.changed.is_empty());
    decode(&out)
}

fn since(authorised_at: Moment, order: Option<Id>) -> TicketSeen {
    TicketSeen {
        authorised_at,
        order,
    }
}

/// Two tickets, one of them placed later: each reads its own first moment, however often it is authorised again.
#[test]
fn one_ticket_before_and_after_placement() {
    let mut s = Seats::open();
    let lead = s.lead;
    may_read(&mut s, Holder::person(lead.person));
    let (a, b) = (s.job("a"), s.job("b"));
    let at_a = s.authorize(lead, &a).at;
    s.v.machine.later(2_000);
    let at_b = s.authorize(lead, &b).at;
    s.v.machine.later(2_000);
    s.authorize(lead, &a);
    assert_eq!(told(&mut s, lead, &a), since(at_a, None));
    let (order, _) = s.redeemed(&a);
    s.v.reopen();
    assert_eq!(told(&mut s, lead, &a), since(at_a, Some(order)));
    assert_eq!(told(&mut s, lead, &b), since(at_b, None));
    let bound: BoundOrder = s.call(lead, verbs::ORDER_BOUND, &OrderRef { order });
    assert_eq!(bound.ticket, a.ticket);
}

/// Everyone else, every other place and every other form of the question get one refusal, which names nothing of the
/// ticket, before the order stands and after.
#[test]
fn only_the_lead_reads_it() {
    let mut s = Seats::open();
    let (lead, carrier) = (s.lead, s.carrier);
    let job = s.job("the lead's");
    let at = s.authorize(lead, &job).at;
    let other = s.v.let_in("OtherLead", None);
    s.v.add_to_room(place(), s.room, other.person);
    let grant = lead_grant(&mut s.v, other);
    let theirs = s.job_of(other, grant, "another lead's", false);
    s.authorize(other, &theirs);
    let member = s.v.let_in("Member", None);
    let at_place = Reach::At(place());
    s.v.give(
        Holder::person(member.person),
        Some(roles::MEMBER),
        &[],
        at_place,
    );
    let ticket = job.ticket.ticket;
    for who in [lead, carrier, member] {
        let word = s.no(who, verbs::ORDER_FOR_TICKET, &ticket);
        assert_eq!(word, core_grant::words::MISSING_POWER);
    }
    let machine = s.v.this_machine();
    for who in [lead, carrier, other].map(|who| Holder::person(who.person)) {
        may_read(&mut s, who);
    }
    may_read(&mut s, machine);
    let mut order = None;
    for _ in 0..2 {
        assert_eq!(told(&mut s, lead, &job), since(at, order));
        let read = verbs::ORDER_FOR_TICKET;
        let missing = refused(s.v.call_as(&lead.key, read.clone(), &id("no ticket"), place()));
        assert_eq!(missing.word, INVALID);
        assert!(!missing.to_string().contains(&ticket.to_hex()));
        let mut answers = vec![
            s.v.owner_answer(read.clone(), &ticket, place()),
            s.v.as_the_machine(read.clone(), &ticket, place()),
            s.v.call_as(&lead.key, read.clone(), &theirs.ticket.ticket, place()),
            s.v.call_as(&lead.key, read.clone(), &(ticket, 7u8), place()),
        ];
        for who in [carrier, other] {
            answers.push(s.v.call_as(&who.key, read.clone(), &ticket, place()));
        }
        let facet = Axis::One(id("within"));
        for away in [elsewhere(), world(), Place { facet, ..place() }] {
            answers.push(s.v.call_as(&lead.key, read.clone(), &ticket, away));
        }
        for answer in answers {
            assert_eq!(refused(answer), missing);
        }
        order = order.or_else(|| Some(s.redeemed(&job).0));
    }
}

/// Tickets authorised before the pack could tell of them read with the moment they had then.
#[test]
fn declaration_forms_and_old_ticket_on_upgrade() {
    let mut old = gpu::declaration();
    old.version = core_pack_api::Version::new(0, 0, 9);
    // Before for_ticket, gpu.order.approved (declared under its power) was not there either.
    old.verbs
        .retain(|verb| verb.name != verbs::ORDER_FOR_TICKET && verb.name != verbs::ORDER_APPROVED);
    let body = Arc::new(Before(old.clone(), gpu::body()));
    let mut s = Seats::of((old, body), now().1);
    let lead = s.lead;
    let (placed, waits) = (s.job("placed before"), s.job("placed after"));
    let at = [&placed, &waits].map(|job| s.authorize(lead, job).at);
    let first = s.redeemed(&placed).0;
    let (gpu, talk) = now();
    let (build, _) = build(&s.scope, gpu, talk);
    upgraded(&mut s.v, build, &[gpu::declaration()]);
    may_read(&mut s, Holder::person(lead.person));
    s.v.machine.later(25_000);
    assert_eq!(told(&mut s, lead, &placed), since(at[0], Some(first)));
    assert_eq!(told(&mut s, lead, &waits), since(at[1], None));
    let second = s.redeemed(&waits).0;
    assert_eq!(told(&mut s, lead, &waits), since(at[1], Some(second)));
}

/// The body reads the ticket's rows and calls nothing; it answers no one for another, no pack, and nothing when a row
/// lies under a ticket, at a place or without a partner it should not.
#[test]
fn body_reads_view_only_and_rejects_corrupted_or_delegated_calls() {
    let mut s = Seats::open();
    let (job, order) = s.ordered("on rows alone");
    let ticket = job.ticket.ticket;
    let all = s.v.rows_and_reopen();
    let find = |table, holds: Id| {
        let own = |(key, _): &&(_, _)| within(key, &table, holds);
        all.iter().find(own).unwrap().clone()
    };
    let authority = find(kinds::TICKET, ticket);
    let binding = find(kinds::BINDING, order);
    let lead = Holder::person(s.lead.person);
    let carrier = Holder::person(s.carrier.person);
    let gpu = pack_holder(&gpu::PACK);
    let mut rows = Rows::new([authority.clone(), binding.clone()]);
    let read = |rows: &Rows, who, whom, ticket: Id| {
        let answer = rows.call_for(who, whom, place(), verbs::ORDER_FOR_TICKET, &ticket);
        answer.map(|answer| decode::<TicketSeen>(&answer.output).order)
    };
    assert_eq!(read(&rows, lead, lead, ticket), Ok(Some(order)));
    for (who, whom) in [(carrier, lead), (lead, carrier), (gpu, gpu)] {
        assert_eq!(read(&rows, who, whom, ticket).unwrap_err().word, INVALID);
    }
    let put = |rows: &mut Rows, key, row: &core_pack_api::rows::store::Row, at| {
        let draft = Draft::new(key, row.kind.clone(), at, row.body.clone());
        rows.apply(Batch::new().put(draft)).unwrap();
    };
    let mut alias = authority.0.clone();
    alias.key = bytes(&(place(), id("alias")));
    put(&mut rows, alias, &authority.1, place());
    assert_eq!(
        read(&rows, lead, lead, id("alias")).unwrap_err().word,
        INVALID
    );
    put(&mut rows, binding.0.clone(), &binding.1, elsewhere());
    assert_eq!(read(&rows, lead, lead, ticket).unwrap_err().word, INVALID);
    rows.apply(Batch::new().delete(binding.0)).unwrap();
    assert_eq!(read(&rows, lead, lead, ticket).unwrap_err().word, INVALID);
}

fn within(
    key: &core_pack_api::rows::store::RowKey,
    table: &core_pack_api::base::register::Name,
    holds: Id,
) -> bool {
    key.table == *table && proofs_host::holds(&key.key, &holds.to_stored())
}
