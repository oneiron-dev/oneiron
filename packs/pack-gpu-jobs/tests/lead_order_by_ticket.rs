//! Direct Gate and body tests for `gpu.order.for_ticket`. No serving loop, device or network.

use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::grant;
use core_gate::types::{CallAnswer, Receipt};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder, powers, roles};
use core_pack_api::forms::Walked;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Change, Draft, Row, RowKey, Stamp, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, Declaration, FormNames,
    HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Version,
};
use core_store::Store;
use pack_gpu_jobs::{self as gpu, forms::*, kinds, purposes, verbs, words};
use pack_notes as notes;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use proptest::prelude::*;
use serde::Serialize;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_ticket_read"), &[text.as_bytes()])
}

fn place() -> Place {
    Place {
        relationship: Axis::One(id("relationship axis")),
        ..Place::whole_world(id("work"))
    }
}

fn sibling_place() -> Place {
    Place {
        relationship: Axis::One(id("other relationship axis")),
        ..Place::whole_world(id("work"))
    }
}

fn child_place() -> Place {
    Place {
        facet: Axis::One(id("child facet")),
        ..place()
    }
}

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..Default::default()
    }
}

fn keyed_order(at: &Place, lead: Id, request: Id) -> Id {
    Id::of(
        purposes::ORDER_BY_KEY,
        &[&bytes(at), lead.as_bytes(), &request.to_stored()],
    )
}

fn ticket_key(at: &Place, ticket: Id) -> RowKey {
    RowKey::new(kinds::TICKET, bytes(&(at, ticket)))
}

fn binding_key(order: Id) -> RowKey {
    let mut key = order.to_stored().to_vec();
    key.push(b'/');
    RowKey::new(kinds::BINDING, key)
}

fn owner_move<T: Serialize>(v: &mut Vault, verb: Name, args: &T) -> Vec<u8> {
    let move_at = ActInput {
        place: Some(place()),
        ..frame(bytes(args))
    };
    done(v.owner_frame(verb.clone(), move_at, place()), &verb).0
}

fn make_room(v: &mut Vault, lead: LetIn) -> Id {
    let room: Id = decode(&owner_move(v, scope::MAKE_ROOM, &scope::Nothing));
    let add = scope::RoomAdd {
        room,
        who: lead.person.0,
        history: scope::History::Full,
        role: None,
    };
    owner_move(v, scope::ADD_TO_ROOM, &add);
    room
}

fn dispatch_task(v: &mut Vault, lead: LetIn, to: Id) -> DispatchSeen {
    let mut create = task::CreateArgs::line("Read order by ticket");
    create.brief.objective = "Track bound order before and after placement".into();
    let task::Created { task, .. } = v.owner(tasks::verbs::CREATE, &create, place());
    v.done_by::<_, task::Dispatched>(
        Some(lead.key),
        tasks::verbs::DISPATCH,
        &task::DispatchArgs {
            gives: vec![task::AssignArgs { task, to }],
        },
        place(),
    );
    let query = DispatchQuery {
        task,
        dispatch_view: true,
    };
    let reply = done(
        v.call(
            Some(lead.key),
            tasks::verbs::GET,
            frame(bytes(&query)),
            place(),
        ),
        &tasks::verbs::GET,
    )
    .0;
    let (prefix, len) = reply.split_last_chunk::<4>().unwrap();
    let (_, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len) as usize);
    decode::<Option<DispatchSeen>>(tail).unwrap()
}

fn make_note(v: &mut Vault, lead: LetIn, ticket: Id) -> Id {
    let text = format!("ticket:{}", ticket.to_hex());
    let args = notes::forms::CreateArgs {
        kind: "observation".into(),
        title: format!("request job: {text}"),
        text,
        tags: vec!["request".into(), "request-job".into()],
        about: vec![],
        overrides: Default::default(),
        source: Source::UserStated,
        written_from: vec![],
        origin: None,
    };
    v.done_by::<_, notes::forms::Created>(Some(lead.key), notes::verbs::CREATE, &args, place())
        .note
}

fn grant_lead(v: &mut Vault, lead: LetIn) -> Id {
    let reach = Reach::At(place());
    let lead_powers = [
        powers::READ,
        tasks::verbs::GET,
        tasks::verbs::BRIEF,
        tasks::verbs::DISPATCH,
        notes::verbs::CREATE,
        verbs::WORKLOAD_PIN,
        verbs::ORDER_AUTHORIZE,
        verbs::ORDER_READ,
        verbs::ORDER_BY_KEY,
        verbs::ORDER_BOUND,
    ];
    v.give(Holder::person(lead.person), None, &lead_powers, reach);
    let shown: grant::Shown = v.owner(grant::SHOW, &(), core_vault::log::log_place());
    shown
        .grants
        .into_iter()
        .find(|(g, _)| {
            g.holder == Holder::person(lead.person) && g.powers.contains(&verbs::ORDER_AUTHORIZE)
        })
        .unwrap()
        .0
        .id
        .0
}

fn build_ticket(
    v: &mut Vault,
    lead: LetIn,
    carrier: LetIn,
    room: Id,
    grant_id: Id,
    tag: &str,
) -> JobTicket {
    let assignment = dispatch_task(v, lead, carrier.person.0);
    let ticket_id = id(tag);
    let request = make_note(v, lead, ticket_id);
    let inputs = vec![("ledger".into(), file_hash(tag.as_bytes()))];
    let pin = WorkloadPin {
        spec: format!("scope form {tag}").into_bytes(),
        scope_form: Name::new("local"),
        args: vec![
            "summarise".into(),
            "ledger-reader".into(),
            "local-3".into(),
            "total".into(),
            "ledger".into(),
            hex::encode(&inputs[0].1),
        ],
        request: Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 128,
            ..Default::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec!["totals.txt".into()],
        retry_safe: false,
        resumable: false,
    };
    let (out, receipt) = done(
        v.call_as(&lead.key, verbs::WORKLOAD_PIN, &pin, place()),
        &verbs::WORKLOAD_PIN,
    );
    let WorkloadRef { workload } = decode(&out);
    JobTicket {
        ticket: ticket_id,
        target: ReturnPath {
            place: place(),
            lead: lead.person.0,
            carrier: carrier.person.0,
            room,
            request,
            task: assignment.task,
            dispatch: assignment.given,
            attempt: assignment.attempt,
            grant: grant_id,
        },
        assignment,
        need: format!("Auditable result for {tag}"),
        prompt: format!("summarise-{tag}"),
        difficulty: Difficulty::Easy,
        deliverable: "totals.txt".into(),
        budget: 500,
        unit: "steps".into(),
        deadline: Moment(v.now() + 120_000),
        entry: "summarise".into(),
        inputs,
        model: "ledger-reader".into(),
        revision: "local-3".into(),
        rule: "total".into(),
        verdict_file: "totals.txt".into(),
        recipient: lead.person.0,
        order: PlaceArgs {
            workload,
            request: None,
            cutoff_ms: Some(1_000),
            limits: Limits {
                machines: vec![receipt.machine],
                ..Default::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::No,
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(request),
        },
    }
}

struct Bench {
    v: Vault,
    lead: LetIn,
    lead_grant: Id,
    carrier: LetIn,
    room: Id,
}

impl Bench {
    fn open(gpu_decl: Declaration, gpu_body: impl CompiledBody + Send + Sync + 'static) -> Self {
        let mut v = Vault::open(
            Build::default()
                .with_pack(gpu_decl.clone(), gpu_body)
                .with_pack(tasks::declaration(), tasks::body())
                .with_pack(notes::declaration(), notes::body()),
        );
        v.install(&tasks::declaration());
        v.install(&notes::declaration());
        v.install(&gpu_decl);
        v.never_ask_for_reversible_work();
        v.give(
            pack_holder(&gpu::PACK),
            None,
            &[tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ],
            Reach::At(place()),
        );
        let lead = v.let_in("Lead", None);
        let carrier = v.let_in("Carrier", None);
        let lead_grant = grant_lead(&mut v, lead);
        v.give(
            Holder::person(carrier.person),
            None,
            &[
                powers::READ,
                tasks::verbs::GET,
                tasks::verbs::BRIEF,
                verbs::ORDER_BY_KEY,
                verbs::ORDER_PLACE_BOUND,
            ],
            Reach::At(place()),
        );
        let room = make_room(&mut v, lead);
        Self {
            v,
            lead,
            lead_grant,
            carrier,
            room,
        }
    }

    fn new() -> Self {
        Self::open(gpu::declaration(), gpu::body())
    }

    fn make_ticket(&mut self, tag: &str) -> JobTicket {
        build_ticket(
            &mut self.v,
            self.lead,
            self.carrier,
            self.room,
            self.lead_grant,
            tag,
        )
    }

    fn authorize(&mut self, ticket: &JobTicket) -> Receipt {
        let (out, receipt) = done(
            self.v
                .call_as(&self.lead.key, verbs::ORDER_AUTHORIZE, ticket, place()),
            &verbs::ORDER_AUTHORIZE,
        );
        assert_eq!(decode::<Id>(&out), ticket.ticket);
        receipt
    }

    fn place(&mut self, ticket: &JobTicket) -> (OrderOutcome, Receipt) {
        let args = Redemption {
            ticket: ticket.ticket,
            request: ticket.target.request,
            expected: Some(ticket.clone()),
        };
        let (out, receipt) = done(
            self.v
                .call_as(&self.carrier.key, verbs::ORDER_PLACE_BOUND, &args, place()),
            &verbs::ORDER_PLACE_BOUND,
        );
        (decode(&out), receipt)
    }

    fn read_ticket(&mut self, who: LetIn, ticket: Id, at: Place) -> (TicketSeen, Receipt) {
        let (out, receipt) = done(
            self.v
                .call_as(&who.key, verbs::ORDER_FOR_TICKET, &ticket, at),
            &verbs::ORDER_FOR_TICKET,
        );
        (decode(&out), receipt)
    }

    fn orders(&mut self) -> Vec<OrderListed> {
        self.v.owner(verbs::ORDER_LIST, &(), place())
    }

    fn stored_row(&mut self, key: &RowKey) -> Row {
        let row = self
            .v
            .stored_rows()
            .into_iter()
            .find(|(k, _)| k == key)
            .expect("row stored")
            .1;
        self.v.reopen();
        row
    }

    fn gpu_rows(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self
            .v
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| k.table.as_str().starts_with("gpu."))
            .collect();
        self.v.reopen();
        rows
    }
}

fn denied(answer: CallAnswer, word: Name) -> Refusal {
    let refusal = refused(answer);
    assert_eq!(refusal.word, word);
    refusal
}

#[test]
fn one_ticket_before_and_after_placement() {
    let mut b = Bench::new();
    let ticket_a = b.make_ticket("ticket-a");
    let ticket_b = b.make_ticket("ticket-b");
    let auth_a = b.authorize(&ticket_a);
    b.v.machine.later(2_000);
    let auth_b = b.authorize(&ticket_b);
    assert!(auth_b.at > auth_a.at);

    let ticket_a_row = b.stored_row(&ticket_key(&place(), ticket_a.ticket));
    assert_eq!(ticket_a_row.stamp.when, auth_a.at);

    b.v.give(
        Holder::person(b.lead.person),
        None,
        &[verbs::ORDER_FOR_TICKET],
        Reach::At(place()),
    );
    b.v.machine.later(5_000);

    // Before placement: returns ticket index stamp and None; no writes, no order, no job start.
    let (seen_a, poll_1) = b.read_ticket(b.lead, ticket_a.ticket, place());
    assert!(poll_1.changed.is_empty());
    assert!(poll_1.at > auth_a.at);
    assert_eq!(
        seen_a,
        TicketSeen {
            authorised_at: auth_a.at,
            order: None,
        }
    );

    // Reading a second ticket reads only that ticket.
    let (seen_b, _) = b.read_ticket(b.lead, ticket_b.ticket, place());
    assert_eq!(
        seen_b,
        TicketSeen {
            authorised_at: auth_b.at,
            order: None,
        }
    );

    // `gpu.order.bound` cannot answer before placement even when the reserved order id is known.
    let reserved_a = keyed_order(&place(), b.lead.person.0, ticket_a.target.request);
    denied(
        b.v.call_as(
            &b.lead.key,
            verbs::ORDER_BOUND,
            &OrderRef { order: reserved_a },
            place(),
        ),
        words::INVALID_BINDING,
    );
    assert!(b.orders().is_empty());

    // Idempotent re-authorization later does not alter the ticket index stamp.
    b.v.machine.later(3_000);
    b.authorize(&ticket_a);
    let (still_a, _) = b.read_ticket(b.lead, ticket_a.ticket, place());
    assert_eq!(still_a, seen_a);

    // Place ticket A at a strictly later moment.
    b.v.machine.later(10_000);
    let (placed_a, place_receipt) = b.place(&ticket_a);
    assert_eq!(placed_a.order, reserved_a);
    assert!(place_receipt.at > auth_a.at);
    let binding_a_row = b.stored_row(&binding_key(placed_a.order));
    assert_eq!(binding_a_row.stamp.when, place_receipt.at);
    assert_ne!(binding_a_row.stamp.when, auth_a.at);

    // After placement, polling later still reports the ticket index stamp (not placement or poll time).
    b.v.machine.later(15_000);
    let (after_a, poll_2) = b.read_ticket(b.lead, ticket_a.ticket, place());
    assert!(poll_2.changed.is_empty());
    assert!(poll_2.at > place_receipt.at);
    assert_eq!(
        after_a,
        TicketSeen {
            authorised_at: auth_a.at,
            order: Some(placed_a.order),
        }
    );

    // `gpu.order.bound` answers after placement; ticket B remains unplaced.
    let bound: BoundOrder = b.v.done_by(
        Some(b.lead.key),
        verbs::ORDER_BOUND,
        &OrderRef {
            order: placed_a.order,
        },
        place(),
    );
    assert_eq!(bound.order.order, placed_a.order);
    let (still_b, _) = b.read_ticket(b.lead, ticket_b.ticket, place());
    assert_eq!(
        still_b,
        TicketSeen {
            authorised_at: auth_b.at,
            order: None,
        }
    );

    // Survives reopen, and needs only `gpu.order.for_ticket` (no lookup outside the view).
    b.v.reopen();
    let revoke = core_grant::fold::TakeBack {
        grant: core_grant::GrantId(b.lead_grant),
    };
    let res =
        b.v.owner_answer(grant::TAKE_BACK, &revoke, core_vault::log::log_place());
    b.v.done_or_confirmed(res, &grant::TAKE_BACK);
    let (reopened_a, poll_3) = b.read_ticket(b.lead, ticket_a.ticket, place());
    assert!(poll_3.changed.is_empty());
    assert_eq!(reopened_a, after_a);
    let (reopened_b, _) = b.read_ticket(b.lead, ticket_b.ticket, place());
    assert_eq!(reopened_b, still_b);

    // No job started and no placements/attempts created by the ticket reads.
    let rows = b.v.stored_rows();
    assert!(
        !rows
            .iter()
            .any(|(k, _)| k.table == kinds::PLACEMENT || k.table == kinds::ATTEMPT)
    );
}

fn assert_no_ticket_details(refusal: &Refusal, ticket: &JobTicket, reserved: Id) {
    let text = format!("{refusal}");
    for secret in [
        ticket.ticket.to_hex(),
        reserved.to_hex(),
        ticket.target.request.to_hex(),
        ticket.target.lead.to_hex(),
        ticket.target.carrier.to_hex(),
        ticket.target.room.to_hex(),
        ticket.need.clone(),
        ticket.prompt.clone(),
    ] {
        assert!(!text.contains(&secret), "refusal leaked {secret}: {text}");
    }
}

fn check_rejections(
    b: &mut Bench,
    ticket: &JobTicket,
    reserved: Id,
    other_lead: LetIn,
    other_ticket: &JobTicket,
) {
    let gpu_rows_before = b.gpu_rows();

    let missing = denied(
        b.v.call_as(
            &b.lead.key,
            verbs::ORDER_FOR_TICKET,
            &id("missing ticket"),
            place(),
        ),
        words::INVALID_BINDING,
    );
    assert_no_ticket_details(&missing, ticket, reserved);

    // Foreign callers holding the power: carrier, another lead, Owner, and this machine.
    assert_eq!(
        denied(
            b.v.call_as(
                &b.carrier.key,
                verbs::ORDER_FOR_TICKET,
                &ticket.ticket,
                place()
            ),
            words::INVALID_BINDING,
        ),
        missing
    );
    assert_eq!(
        denied(
            b.v.call_as(
                &other_lead.key,
                verbs::ORDER_FOR_TICKET,
                &ticket.ticket,
                place()
            ),
            words::INVALID_BINDING,
        ),
        missing
    );
    assert_eq!(
        denied(
            b.v.owner_answer(verbs::ORDER_FOR_TICKET, &ticket.ticket, place()),
            words::INVALID_BINDING,
        ),
        missing
    );
    assert_eq!(
        denied(
            b.v.as_this_machine(verbs::ORDER_FOR_TICKET, &ticket.ticket, place()),
            words::INVALID_BINDING,
        ),
        missing
    );
    // Lead cannot read another lead's ticket either.
    assert_eq!(
        denied(
            b.v.call_as(
                &b.lead.key,
                verbs::ORDER_FOR_TICKET,
                &other_ticket.ticket,
                place()
            ),
            words::INVALID_BINDING,
        ),
        missing
    );

    // Wrong places (sibling, wider/parent, narrower/child, another world) even with Vault grant.
    for wrong in [
        sibling_place(),
        Place::whole_world(id("work")),
        child_place(),
        Place::whole_world(id("another world")),
    ] {
        assert_eq!(
            denied(
                b.v.call_as(&b.lead.key, verbs::ORDER_FOR_TICKET, &ticket.ticket, wrong),
                words::INVALID_BINDING,
            ),
            missing
        );
    }

    // Trailing bytes on the input frame are rejected alike.
    let mut trailing = bytes(&ticket.ticket);
    trailing.push(7);
    assert_eq!(
        denied(
            b.v.call(
                Some(b.lead.key),
                verbs::ORDER_FOR_TICKET,
                frame(trailing),
                place(),
            ),
            words::INVALID_BINDING,
        ),
        missing
    );

    let gpu_rows_after = b.gpu_rows();
    assert_eq!(gpu_rows_before, gpu_rows_after);
}

#[test]
fn only_the_lead_reads_it() {
    let decl = gpu::declaration();
    assert!(
        decl.words
            .role_presets
            .iter()
            .all(|preset| !preset.powers.contains(&verbs::ORDER_FOR_TICKET)),
        "gpu.order.for_ticket must not be in any role preset"
    );

    let mut b = Bench::new();
    let ticket = b.make_ticket("lead-only");
    let auth = b.authorize(&ticket);
    let reserved = keyed_order(&place(), b.lead.person.0, ticket.target.request);

    // Second lead with its own ticket at the same place.
    let other_lead = b.v.let_in("OtherLead", None);
    let other_grant = grant_lead(&mut b.v, other_lead);
    owner_move(
        &mut b.v,
        scope::ADD_TO_ROOM,
        &scope::RoomAdd {
            room: b.room,
            who: other_lead.person.0,
            history: scope::History::Full,
            role: None,
        },
    );
    let other_ticket = build_ticket(
        &mut b.v,
        other_lead,
        b.carrier,
        b.room,
        other_grant,
        "other-lead-ticket",
    );
    let (out, other_auth) = done(
        b.v.call_as(
            &other_lead.key,
            verbs::ORDER_AUTHORIZE,
            &other_ticket,
            place(),
        ),
        &verbs::ORDER_AUTHORIZE,
    );
    assert_eq!(decode::<Id>(&out), other_ticket.ticket);

    // Presets (member and guest) and ungranted lead/carrier receive earlier Gate denial.
    let member = b.v.let_in("Member", None);
    let guest = b.v.let_in("Guest", None);
    b.v.give(
        Holder::person(member.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place()),
    );
    b.v.give(
        Holder::person(guest.person),
        Some(roles::GUEST),
        &[],
        Reach::At(place()),
    );
    for caller in [b.lead, b.carrier, member, guest] {
        denied(
            b.v.call_as(
                &caller.key,
                verbs::ORDER_FOR_TICKET,
                &ticket.ticket,
                place(),
            ),
            core_grant::words::MISSING_POWER,
        );
    }

    // Scoped grant at `place()` allows `place()` and gets Gate denial at another place.
    b.v.give(
        Holder::person(b.lead.person),
        None,
        &[verbs::ORDER_FOR_TICKET],
        Reach::At(place()),
    );
    denied(
        b.v.call_as(
            &b.lead.key,
            verbs::ORDER_FOR_TICKET,
            &ticket.ticket,
            sibling_place(),
        ),
        core_grant::words::MISSING_POWER,
    );

    // Grant `ORDER_FOR_TICKET` broadly so foreign/wrong-place attempts reach the body.
    let machine = b.v.this_machine();
    for holder in [
        Holder::person(b.lead.person),
        Holder::person(other_lead.person),
        Holder::person(b.carrier.person),
        machine,
    ] {
        b.v.give(holder, None, &[verbs::ORDER_FOR_TICKET], Reach::Vault);
    }

    // Before placement: lead reads its own, other_lead reads its own, all wrong calls reject alike.
    assert_eq!(
        b.read_ticket(b.lead, ticket.ticket, place()).0,
        TicketSeen {
            authorised_at: auth.at,
            order: None,
        }
    );
    assert_eq!(
        b.read_ticket(other_lead, other_ticket.ticket, place()).0,
        TicketSeen {
            authorised_at: other_auth.at,
            order: None,
        }
    );
    check_rejections(&mut b, &ticket, reserved, other_lead, &other_ticket);
    assert!(b.orders().is_empty());

    // After placement: lead reads Some(order), all wrong calls still reject alike with no writes.
    b.v.machine.later(4_000);
    let (placed, _) = b.place(&ticket);
    assert_eq!(
        b.read_ticket(b.lead, ticket.ticket, place()).0,
        TicketSeen {
            authorised_at: auth.at,
            order: Some(placed.order),
        }
    );
    check_rejections(&mut b, &ticket, reserved, other_lead, &other_ticket);
    assert_eq!(b.orders().len(), 1);
}

/// The prior pack pin without `gpu.order.for_ticket`, for testing upgrade compatibility.
struct PriorGpu(Declaration, gpu::GpuBody);

impl CompiledBody for PriorGpu {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_ne!(name, &verbs::ORDER_FOR_TICKET);
        self.1.call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.1.hook(hook, cx, view, point)
    }
}

#[test]
fn declaration_forms_and_old_ticket_on_upgrade() {
    // 1. Declaration checks.
    let decl = gpu::declaration();
    core_pack::validate(&decl).expect("declaration validates");
    let verb = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::ORDER_FOR_TICKET)
        .expect("ORDER_FOR_TICKET declared");
    assert!(matches!(verb.access, core_pack_api::Access::Read) && !verb.is_write());
    assert_eq!(verb.input, names::TICKET_ID);
    assert_eq!(verb.output, names::TICKET_SEEN);
    assert!(verb.effects.is_empty() && verb.ports.is_empty());
    assert!(verb.money.is_none() && verb.losses.is_empty());
    assert!(!decl.grant_asked.powers.contains(&verbs::ORDER_FOR_TICKET));
    assert!(!decl.direct_only.contains(&verbs::ORDER_FOR_TICKET));
    assert!(
        decl.words
            .role_presets
            .iter()
            .all(|preset| !preset.powers.contains(&verbs::ORDER_FOR_TICKET))
    );

    // 2. Form walk checks (walked once, exact Rust types).
    let mut walked = FormNames::default();
    gpu::forms(&mut walked);
    walked.against(&decl).expect("every form walked once");
    assert!(walked.twice().is_empty());
    let seen_entries: Vec<_> = walked
        .0
        .iter()
        .filter(|(n, _)| n == &names::TICKET_SEEN)
        .collect();
    assert_eq!(
        seen_entries,
        vec![&(
            names::TICKET_SEEN,
            Walked::Form(std::any::type_name::<TicketSeen>())
        )]
    );
    let id_entries: Vec<_> = walked
        .0
        .iter()
        .filter(|(n, _)| n == &names::TICKET_ID)
        .collect();
    assert_eq!(
        id_entries,
        vec![&(names::TICKET_ID, Walked::Form(std::any::type_name::<Id>()))]
    );

    // 3. Postcard wire layout: `authorised_at`, then `order`.
    let sample_order = id("sample order");
    let none = TicketSeen {
        authorised_at: Moment(12_345),
        order: None,
    };
    let some = TicketSeen {
        authorised_at: Moment(67_890),
        order: Some(sample_order),
    };
    assert_eq!(bytes(&none), bytes(&(Moment(12_345), Option::<Id>::None)));
    assert_eq!(bytes(&some), bytes(&(Moment(67_890), Some(sample_order))));
    assert_eq!(decode::<TicketSeen>(&bytes(&none)), none);
    assert_eq!(decode::<TicketSeen>(&bytes(&some)), some);

    // 4. Old-ticket read on upgrade from a prior pack without `gpu.order.for_ticket`.
    let mut old = decl.clone();
    old.version = Version::new(0, 2, 0);
    old.verbs.retain(|v| v.name != verbs::ORDER_FOR_TICKET);
    core_pack::validate(&old).expect("prior declaration validates");

    let mut b = Bench::open(old.clone(), PriorGpu(old.clone(), gpu::body()));
    let old_unplaced = b.make_ticket("old-unplaced");
    let old_placed = b.make_ticket("old-placed");
    let auth_unplaced = b.authorize(&old_unplaced);
    b.v.machine.later(2_000);
    let auth_placed = b.authorize(&old_placed);
    b.v.machine.later(3_000);
    let (placed_before, place_before_receipt) = b.place(&old_placed);
    assert!(place_before_receipt.at > auth_placed.at);

    // Before upgrade, the new verb does not exist in the vault.
    denied(
        b.v.owner_answer(verbs::ORDER_FOR_TICKET, &old_unplaced.ticket, place()),
        core_gate::words::NO_SUCH_VERB,
    );

    // Upgrade to the new declaration and body via `pack.accept_upgrade`.
    b.v.build = Build::default()
        .with_pack(decl.clone(), gpu::body())
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body());
    b.v.reopen();
    let accept = core_pack::verbs::ACCEPT_UPGRADE;
    done(
        b.v.owner_frame(
            accept.clone(),
            frame(decl.encode()),
            core_vault::log::log_place(),
        ),
        &accept,
    );
    b.v.give(
        Holder::person(b.lead.person),
        None,
        &[verbs::ORDER_FOR_TICKET],
        Reach::At(place()),
    );
    b.v.machine.later(25_000);

    // Old tickets written before upgrade read with their original ticket index stamps.
    assert_eq!(
        b.read_ticket(b.lead, old_unplaced.ticket, place()).0,
        TicketSeen {
            authorised_at: auth_unplaced.at,
            order: None,
        }
    );
    assert_eq!(
        b.read_ticket(b.lead, old_placed.ticket, place()).0,
        TicketSeen {
            authorised_at: auth_placed.at,
            order: Some(placed_before.order),
        }
    );

    // Placing the pre-upgrade unplaced ticket after upgrade keeps its pre-upgrade stamp.
    b.v.machine.later(10_000);
    let (placed_after, place_after_receipt) = b.place(&old_unplaced);
    assert!(place_after_receipt.at > auth_unplaced.at);
    b.v.machine.later(10_000);
    assert_eq!(
        b.read_ticket(b.lead, old_unplaced.ticket, place()).0,
        TicketSeen {
            authorised_at: auth_unplaced.at,
            order: Some(placed_after.order),
        }
    );
}

/// Fails if the body attempts ANY lookup outside `View`.
struct PanicCalls;

impl CoreCalls for PanicCalls {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        panic!("for_ticket must not call verb {verb}")
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        panic!("for_ticket must not inspect port outcomes")
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        panic!("for_ticket must not call port {}", call.port)
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        panic!("for_ticket must not stage blobs")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        panic!("for_ticket must not read blobs")
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        panic!("for_ticket must not call memory")
    }
}

fn call_body(
    store: &Store,
    actor: Holder,
    for_whom: Holder,
    at_place: Place,
    now: Moment,
    ticket: Id,
) -> Result<Answer, Refusal> {
    let view = store.snapshot();
    let cx = ActContext {
        actor,
        for_whom,
        place: at_place,
        settings: Default::default(),
        at: now,
        act: id("direct body call"),
        scope: ScopeValue::nothing(actor.id, now),
    };
    gpu::body().call(
        &verbs::ORDER_FOR_TICKET,
        &cx,
        &view,
        &frame(bytes(&ticket)).encode(),
        &PanicCalls,
    )
}

fn put_raw(
    store: &mut core_store::WriteHandle,
    key: RowKey,
    row: &Row,
    when: Moment,
    place: Place,
) {
    let draft = Draft::new(key, row.kind.clone(), place, row.body.clone());
    let stamp = Stamp {
        who: row.stamp.who,
        when,
        basis: row.stamp.basis,
        machine: row.stamp.machine,
    };
    store
        .apply(Change::from_batch(Batch::new().put(draft), &stamp))
        .unwrap();
}

#[test]
fn body_reads_view_only_and_rejects_corrupted_or_delegated_calls() {
    let mut b = Bench::new();
    let ticket = b.make_ticket("direct-body");
    b.authorize(&ticket);
    let t_key = ticket_key(&place(), ticket.ticket);
    let order_id = keyed_order(&place(), b.lead.person.0, ticket.target.request);
    let b_key = binding_key(order_id);
    let t_row = b.stored_row(&t_key);
    let b_row_unplaced = b.stored_row(&b_key);
    let (placed, _) = b.place(&ticket);
    assert_eq!(placed.order, order_id);
    let b_row_placed = b.stored_row(&b_key);

    let (store, mut write) = Store::open_in_memory();
    put_raw(&mut write, t_key.clone(), &t_row, Moment(1_000), place());
    put_raw(
        &mut write,
        b_key.clone(),
        &b_row_unplaced,
        Moment(2_000),
        place(),
    );

    let lead_holder = Holder::person(b.lead.person);
    let carrier_holder = Holder::person(b.carrier.person);

    // Valid unplaced read with PanicCalls proves zero lookups outside the view and empty batch.
    let ans = call_body(
        &store,
        lead_holder,
        lead_holder,
        place(),
        Moment(9_999),
        ticket.ticket,
    )
    .expect("lead reads unplaced");
    assert!(ans.batch.is_empty());
    assert_eq!(
        decode::<TicketSeen>(&ans.output),
        TicketSeen {
            authorised_at: Moment(1_000),
            order: None,
        }
    );

    // Delegated call (`actor != for_whom`) and pack holder are refused INVALID_BINDING.
    assert_eq!(
        call_body(
            &store,
            carrier_holder,
            lead_holder,
            place(),
            Moment(9_999),
            ticket.ticket
        )
        .unwrap_err()
        .word,
        words::INVALID_BINDING
    );
    assert_eq!(
        call_body(
            &store,
            lead_holder,
            carrier_holder,
            place(),
            Moment(9_999),
            ticket.ticket
        )
        .unwrap_err()
        .word,
        words::INVALID_BINDING
    );
    let pack = pack_holder(&gpu::PACK);
    assert_eq!(
        call_body(&store, pack, pack, place(), Moment(9_999), ticket.ticket)
            .unwrap_err()
            .word,
        words::INVALID_BINDING
    );

    // Placed binding with newer stamp still answers the ticket index stamp (1_000).
    put_raw(
        &mut write,
        b_key.clone(),
        &b_row_placed,
        Moment(5_000),
        place(),
    );
    let ans = call_body(
        &store,
        lead_holder,
        lead_holder,
        place(),
        Moment(9_999),
        ticket.ticket,
    )
    .expect("lead reads placed");
    assert!(ans.batch.is_empty());
    assert_eq!(
        decode::<TicketSeen>(&ans.output),
        TicketSeen {
            authorised_at: Moment(1_000),
            order: Some(order_id),
        }
    );

    // Ticket row pointing at another ticket id's key is rejected (`authority.ticket.ticket != ticket`).
    let wrong_ticket = id("aliased ticket");
    put_raw(
        &mut write,
        ticket_key(&place(), wrong_ticket),
        &t_row,
        Moment(1_000),
        place(),
    );
    assert_eq!(
        call_body(
            &store,
            lead_holder,
            lead_holder,
            place(),
            Moment(9_999),
            wrong_ticket
        )
        .unwrap_err()
        .word,
        words::INVALID_BINDING
    );

    // Binding row stored at a narrower sub-place than the call's place is rejected.
    put_raw(
        &mut write,
        b_key.clone(),
        &b_row_placed,
        Moment(5_000),
        child_place(),
    );
    assert_eq!(
        call_body(
            &store,
            lead_holder,
            lead_holder,
            place(),
            Moment(9_999),
            ticket.ticket
        )
        .unwrap_err()
        .word,
        words::INVALID_BINDING
    );

    // Missing binding (e.g. after order erase) is rejected.
    write
        .apply(Change::from_batch(Batch::new().delete(b_key), &t_row.stamp))
        .unwrap();
    assert_eq!(
        call_body(
            &store,
            lead_holder,
            lead_holder,
            place(),
            Moment(9_999),
            ticket.ticket
        )
        .unwrap_err()
        .word,
        words::INVALID_BINDING
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ticket_seen_postcard_field_order_holds(
        auth_ms in any::<u64>(),
        order_seed in prop::option::of(any::<[u8; 16]>()),
    ) {
        let order = order_seed.map(|s| Id::of(Purpose::new("gpu.test_prop"), &[&s]));
        let seen = TicketSeen {
            authorised_at: Moment(auth_ms),
            order,
        };
        let encoded = bytes(&seen);
        prop_assert_eq!(&encoded, &bytes(&(Moment(auth_ms), order)));
        prop_assert_eq!(decode::<TicketSeen>(&encoded), seen);
    }
}
