use super::*;
use crate::core_body::part_a::testing::{Bench, id, output as decode, world};
use core_people::PersonKind;
use proofs_host::{Build, Vault};

struct Fixture {
    bench: Bench,
    owner: Holder,
    user: Holder,
    seat: Seat,
    project: Id,
    root: Id,
}

impl Fixture {
    fn new() -> Self {
        let (mut b, owner, root) = Bench::with_project_root();
        let user = b.person("resident", PersonKind::Agent);
        let key =
            core_secret::PublicKey::from_stored(&[core_secret::SIGNATURE_FORMAT; 33]).unwrap();
        b.folded.people.bind_key(PersonId(user.id), key);
        let garden = b.start_project(owner, root, "garden", &[PersonId(user.id)]);
        Self {
            bench: b,
            owner,
            user,
            seat: Seat {
                subject: "seat".into(),
                key: key.id(),
                place: world(),
            },
            root: root.0,
            project: garden.0,
        }
    }
    fn call<A: Serialize>(&mut self, name: Name, args: A) -> Result<CoreAnswer, Refusal> {
        self.bench.call(&name, self.owner, world(), &args)
    }
    fn list(&mut self) -> Listing {
        decode(&self.call(LIST, ()).unwrap())
    }
    fn begin(&mut self, ticket: &str) -> Request {
        self.call(BRIDGE, begin(ticket, std::slice::from_ref(&self.seat)))
            .unwrap();
        let listing = self.list();
        assert_eq!(
            listing.endpoint.as_deref(),
            Some("https://example.test/mcp")
        );
        assert!(listing.locked.contains(&self.root));
        assert!(!listing.locked.contains(&self.project));
        assert_eq!(listing.requests.len(), 1);
        let request = listing.requests[0].clone();
        assert_eq!(request.residents, vec![self.user.id]);
        assert!(request.projects.is_empty());
        assert_eq!(request.redirect_uri, "https://example.test/cb?x=1");
        let ask = ck::read_ask(&self.bench.view(), ck::AskId(request.ask.unwrap()))
            .unwrap()
            .0;
        assert!(ask.state.is_waiting());
        assert!(ask.reached().contains(&PersonId(self.owner.id)));
        request
    }
    fn finish(&mut self, ticket: &str, consent: Option<Browser>) -> Result<Reply, Refusal> {
        self.call(BRIDGE, finish(ticket, consent))
            .map(|answer| decode(&answer))
    }

    fn version(&self) -> Id {
        let rows = self.bench.view().scan(&kind().table, b"");
        assert_eq!(rows.len(), 1);
        rows[0].1.version()
    }

    fn closed(&mut self, request: Request) {
        let (ask, _) = ck::read_ask(&self.bench.view(), ck::AskId(request.ask.unwrap())).unwrap();
        assert!(!ask.state.is_waiting());
        assert!(self.list().requests.is_empty());
        let deny = Deny {
            request: request.request,
        };
        assert!(self.call(DENY, deny).is_err());
    }

    fn approve(&mut self, request: &Request, person: Id, project: Id) -> Result<Link, Refusal> {
        let mut approval = approval(request, person, vec![project]);
        approval.length = Length::Week;
        self.call(APPROVE, approval).map(|a| decode(&a))
    }

    fn event(&mut self, connection: &str, event: Event) -> Result<Reply, Refusal> {
        self.call(BRIDGE, token(connection, &self.seat, event))
            .map(|a| decode(&a))
    }
}

#[test]
fn owner_actions_change_the_subscribed_row_and_close_the_ask_once() {
    let mut f = Fixture::new();
    let request = f.begin("first");
    let before = f.version();
    for (person, project) in [
        (f.owner.id, f.project),
        (f.user.id, f.root),
        (f.user.id, id("unknown")),
    ] {
        assert!(f.approve(&request, person, project).is_err());
    }
    assert_eq!(before, f.version());
    let link = f.approve(&request, f.user.id, f.project).unwrap();
    assert_ne!(before, f.version());
    f.closed(request);
    assert!(f.finish("different", None).is_err());
    assert_eq!(
        f.finish("first", None).unwrap().connection.as_ref(),
        Some(&link.connection)
    );
    assert!(f.finish("first", None).is_err());
    let previous = f.list().connections[0].expires_at;
    let used = f.event(&link.connection, Event::Use).unwrap();
    assert_eq!(used.places.len(), 1);
    assert_eq!(used.places[0].project, Axis::One(f.project));
    f.event(&link.connection, Event::Refresh).unwrap();
    let row = &f.list().connections[0];
    assert!(row.refreshed_at.is_some() && row.last_used_at.is_some());
    assert!(row.expires_at > previous);
    assert!(
        f.call(UPDATE, edit(&link.connection, f.root, Length::Week))
            .is_err()
    );
    f.call(UPDATE, edit(&link.connection, f.project, Length::Unlimited))
        .unwrap();
    assert_eq!(f.list().connections[0].expires_at, None);
    f.call(ROTATE, &link).unwrap();
    let signed_out = &f.list().connections[0];
    assert_eq!(signed_out.state, State::SignedOut);
    assert_eq!(signed_out.length, Length::Unlimited);
    assert_eq!(signed_out.projects, vec![f.project]);
    for event in [Event::Use, Event::Refresh] {
        assert!(f.event(&link.connection, event).is_err());
    }
    let denied = f.begin("second");
    f.call(
        DENY,
        Deny {
            request: denied.request,
        },
    )
    .unwrap();
    assert!(f.finish("second", None).unwrap().connection.is_none());
    assert!(f.list().requests.is_empty());
}

#[test]
fn code_is_single_use_selection_bound_and_revocation_blocks_all_resource_workers() {
    let mut f = Fixture::new();
    f.begin("browser");
    let digest = "a".repeat(64);
    let selection = Selection {
        person: f.user.id,
        projects: vec![f.project],
        length: Length::Quarter,
    };
    let issued: Issued = decode(&f.call(CODE, (&selection, &digest)).unwrap());
    assert_eq!(issued.ends_at, f.bench.now().0 + WAIT_MS);
    let browser = |length| {
        Some(Browser {
            length,
            ..voucher("seat", selection.projects.clone(), Some(&digest))
        })
    };
    assert!(f.finish("browser", browser(Length::Unlimited)).is_err());
    let connection = f
        .finish("browser", browser(Length::Quarter))
        .unwrap()
        .connection
        .unwrap();
    f.begin("again");
    assert!(f.finish("again", browser(Length::Quarter)).is_err());
    f.event(&connection, Event::Exchange).unwrap();
    f.call(
        REVOKE,
        Link {
            connection: connection.clone(),
        },
    )
    .unwrap();
    for event in [Event::Exchange, Event::Use, Event::Refresh] {
        assert!(f.event(&connection, event).is_err());
    }
    assert_eq!(f.list().connections[0].state, State::Revoked);
}

#[test]
fn every_form_is_owner_only_and_the_four_axes_fail_closed() {
    let mut f = Fixture::new();
    for verb in [APPROVE, DENY, UPDATE, REVOKE, ROTATE, CODE, BRIDGE] {
        let not = f.bench.call(&verb, f.user, world(), &()).unwrap_err();
        assert_eq!(not.word, words::OWNERS_ONLY);
    }

    let request = f.begin("approved");
    f.approve(&request, f.user.id, f.project).unwrap();
    f.begin("pending");
    assert_eq!(f.list().connections[0].state, State::Active);
    let probe = Probe {
        ticket: Some("approved".into()),
    };
    let reply: Reply = decode(&f.call(STATUS, &probe).unwrap());
    assert!(reply.ready);

    let listing = f.bench.call(&LIST, f.user, world(), &()).unwrap();
    assert_eq!(
        listing.output,
        postcard::to_allocvec(&Listing::default()).unwrap()
    );
    let status = f.bench.call(&STATUS, f.user, world(), &probe).unwrap();
    assert_eq!(
        status.output,
        postcard::to_allocvec(&Reply::default()).unwrap()
    );
    let malformed = f.bench.call(&STATUS, f.user, world(), &()).unwrap_err();
    assert_eq!(malformed.word, words::INPUT_UNREADABLE);

    for place in [
        Place {
            world: id("different"),
            ..world()
        },
        Place {
            relationship: Axis::One(id("room")),
            ..world()
        },
        Place {
            facet: Axis::One(id("facet")),
            ..world()
        },
        Place {
            project: Axis::One(f.root),
            ..world()
        },
    ] {
        let seat = Seat {
            place,
            ..f.seat.clone()
        };
        f.call(BRIDGE, register(&[seat])).unwrap();
        assert!(f.list().locked.contains(&f.project));
    }
    f.call(BRIDGE, register(std::slice::from_ref(&f.seat)))
        .unwrap();
    assert!(!f.list().locked.contains(&f.project));
    let (row, mut body) = read_entity(&f.bench.view(), &EntityId(f.project)).unwrap();
    body.level = level::PRIVATE;
    body.label = "renamed".into();
    let entity = RowKey::by_id(core_rows::memory::TABLE_ENTITY, f.project);
    f.bench
        .apply(
            f.owner.id,
            Batch::new().put(Draft::of(entity, row.kind, row.place, &body)),
        )
        .unwrap();
    assert!(f.list().locked.contains(&f.project));
}

#[test]
fn abandoned_browser_expires_by_a_vault_commit_and_cannot_be_answered_late() {
    let mut f = Fixture::new();
    let request = f.begin("abandoned");
    let before = f.version();
    f.bench.n = request.ends_at - 1;
    f.call(BRIDGE, Change::Sweep).unwrap();
    assert_eq!(f.bench.now().0, request.ends_at);
    assert_ne!(before, f.version());
    f.closed(request);
    assert!(f.finish("abandoned", None).is_err());
}

fn project_seats() -> (Vault, Id, [(Id, Seat); 2]) {
    let mut vault = Vault::open(Build::default());
    let user = vault.let_in_agent("resident", None);
    let seats = ["seat-a", "seat-b"].map(|subject| {
        let place = vault.start_project(subject, world().world);
        vault.seat_on_project(place, user.person);
        let Axis::One(project) = place.project else {
            panic!("expected a project place")
        };
        let seat = Seat {
            subject: subject.into(),
            key: user.key.0,
            place,
        };
        (project, seat)
    });
    (vault, user.person.0, seats)
}

fn registration(seats: &[Seat]) -> Registration {
    Registration {
        endpoint: "https://example.test/mcp".into(),
        seats: seats.to_vec(),
    }
}

fn begin(ticket: &str, seats: &[Seat]) -> Change {
    Change::Begin(Incoming {
        registration: registration(seats),
        ticket: ticket.into(),
        client: "unverified label".into(),
        client_id: "client".into(),
        redirect_uri: "https://example.test/cb?x=1".into(),
        redirect_host: "example.test".into(),
        scope: "mcp".into(),
    })
}

fn approval(request: &Request, person: Id, projects: Vec<Id>) -> Approve {
    Approve {
        request: request.request.clone(),
        person,
        projects,
        length: Length::default(),
    }
}

fn finish(ticket: &str, consent: Option<Browser>) -> Change {
    Change::Finish {
        ticket: ticket.into(),
        deny: false,
        consent,
    }
}

fn voucher(subject: &str, projects: Vec<Id>, digest: Option<&str>) -> Browser {
    Browser {
        subject: subject.into(),
        projects,
        length: Length::default(),
        digest: digest.map(str::to_owned),
    }
}

fn consent(ticket: &str, subject: &str, projects: Vec<Id>, digest: Option<&str>) -> Change {
    finish(ticket, Some(voucher(subject, projects, digest)))
}

fn edit(connection: &str, project: Id, length: Length) -> Edit {
    Edit {
        connection: connection.into(),
        projects: vec![project],
        length,
    }
}

fn token(connection: &str, seat: &Seat, event: Event) -> Change {
    Change::Token {
        connection: connection.into(),
        seat: seat.clone(),
        event,
    }
}

fn register(seats: &[Seat]) -> Change {
    Change::Register(registration(seats))
}

fn bridge(vault: &mut Vault, change: Change) -> Reply {
    vault.owner(BRIDGE, &change, vault_place())
}

#[track_caller]
fn assert_refused(vault: &mut Vault, verb: Name, args: impl Serialize) {
    let answer = vault.owner_answer(verb, &args, vault_place());
    assert_eq!(proofs_host::refused(answer).word, REFUSED);
}

#[test]
fn begin_offers_each_seat_but_approval_selects_one_by_project() {
    let (mut vault, person, [(a, seat_a), (b, seat_b)]) = project_seats();
    let seats = [seat_a, seat_b];
    for (ticket, project, seat) in [("first", a, &seats[0]), ("second", b, &seats[1])] {
        let reply = bridge(&mut vault, begin(ticket, &seats));
        let subjects: Vec<_> = reply.residents.iter().map(|r| r.subject.as_str()).collect();
        assert_eq!(subjects, ["seat-a", "seat-b"]);
        for id in [a, b] {
            assert!(reply.projects.iter().any(|p| p.id == id && !p.locked));
        }
        let listing: Listing = vault.owner(LIST, &(), vault_place());
        let [request] = listing.requests.as_slice() else {
            panic!("expected one pending request")
        };
        assert_eq!(request.residents, [person]);
        assert_eq!(request.person, Some(person));
        let approval = |projects| approval(request, person, projects);
        for invalid in [vec![], vec![project, project], vec![a, b]] {
            assert_refused(&mut vault, APPROVE, approval(invalid));
        }
        let _: Link = vault.owner(APPROVE, &approval(vec![project]), vault_place());
        assert_eq!(
            bridge(&mut vault, finish(ticket, None)).seat.as_ref(),
            Some(seat)
        );
    }
}

#[test]
fn browser_and_cli_vouchers_require_the_subject_covering_the_selection() {
    let (mut vault, person, [(a, seat_a), (b, seat_b)]) = project_seats();
    let seats = [seat_a, seat_b];
    for (project, seat, other) in [(a, &seats[0], &seats[1]), (b, &seats[1], &seats[0])] {
        let ticket = format!("code-{}", seat.subject);
        bridge(&mut vault, begin(&ticket, &seats));
        let choice = Selection {
            person,
            projects: vec![project],
            length: Length::default(),
        };
        let digest = "a".repeat(64);
        let _: Issued = vault.owner(CODE, &(&choice, &digest), vault_place());
        let redeem = |s: &Seat| consent(&ticket, &s.subject, vec![project], Some(&digest));
        assert_refused(&mut vault, BRIDGE, redeem(other));
        assert_eq!(bridge(&mut vault, redeem(seat)).seat.as_ref(), Some(seat));

        let cli = format!("cli-{}", seat.subject);
        bridge(&mut vault, begin(&cli, &seats));
        let legacy = consent(&cli, &seat.subject, vec![project], None);
        assert_eq!(bridge(&mut vault, legacy).seat.as_ref(), Some(seat));
    }
}

#[test]
fn sessions_follow_the_exact_live_binding_not_other_seats_of_the_person() {
    let (mut vault, _, [(a, seat_a), (b, seat_b)]) = project_seats();
    bridge(&mut vault, begin("first", std::slice::from_ref(&seat_a)));
    let approved = bridge(&mut vault, consent("first", "seat-a", vec![a], None));
    let connection = approved.connection.unwrap();
    let token = |event| token(&connection, &seat_a, event);
    let edit = |project| edit(&connection, project, Length::Week);
    bridge(&mut vault, register(&[seat_a.clone(), seat_b.clone()]));
    for event in [Event::Use, Event::Refresh] {
        assert_eq!(bridge(&mut vault, token(event)).places, [seat_a.place]);
    }
    vault.owner::<_, ()>(UPDATE, &edit(a), vault_place());
    assert_refused(&mut vault, UPDATE, edit(b));

    let mut narrower = seat_a.clone();
    narrower.place.facet = Axis::One(id("facet"));
    let mut wider = seat_a.clone();
    wider.place = world();
    let mut rekeyed = seat_a.clone();
    rekeyed.key = vault.unadmitted_key().0;
    for seats in [vec![seat_b], vec![narrower], vec![wider], vec![rekeyed]] {
        bridge(&mut vault, register(&seats));
        for event in [Event::Use, Event::Refresh] {
            assert_refused(&mut vault, BRIDGE, token(event));
        }
        assert_refused(&mut vault, UPDATE, edit(a));
    }

    bridge(&mut vault, register(std::slice::from_ref(&seat_a)));
    vault.set_project_seats(seat_a.place, &[], None);
    assert_refused(&mut vault, BRIDGE, token(Event::Use));
    assert_refused(&mut vault, UPDATE, edit(a));
}

#[test]
fn overlapping_seats_require_explicit_consent_but_do_not_block_a_bound_session() {
    let (mut vault, person, [(a, seat_a), (b, _)]) = project_seats();
    let all = Seat {
        subject: "seat-all".into(),
        place: world(),
        key: seat_a.key,
    };
    let seats = [seat_a.clone(), all.clone()];
    bridge(&mut vault, begin("overlap", &seats));
    let listing: Listing = vault.owner(LIST, &(), vault_place());
    let approval = approval(&listing.requests[0], person, vec![a]);
    assert_refused(&mut vault, APPROVE, approval);
    let mut choice = Selection {
        person,
        projects: vec![a],
        length: Length::default(),
    };
    let digest = "b".repeat(64);
    assert_refused(&mut vault, CODE, (&choice, &digest));
    assert_refused(
        &mut vault,
        BRIDGE,
        consent("overlap", "seat-all", vec![a], None),
    );
    let reply = bridge(&mut vault, consent("overlap", "seat-a", vec![a], None));
    assert_eq!(reply.seat.as_ref(), Some(&seat_a));
    let connection = reply.connection.unwrap();
    vault.owner::<_, ()>(UPDATE, &edit(&connection, a, Length::Week), vault_place());
    let token = token(&connection, &seat_a, Event::Refresh);
    assert_eq!(bridge(&mut vault, token).length, Some(Length::Week));

    // Only the whole-world seat covers both. The browser may order them differently.
    bridge(&mut vault, begin("both", &seats));
    choice.projects.push(b);
    let _: Issued = vault.owner(CODE, &(&choice, &digest), vault_place());
    let both = consent("both", "seat-all", vec![b, a], Some(&digest));
    assert_eq!(bridge(&mut vault, both).seat, Some(all));
}

#[test]
fn duplicate_subjects_disable_both_seats_even_when_their_projects_differ() {
    let (mut vault, person, [(a, mut first), (b, mut second)]) = project_seats();
    first.subject = "dup".into();
    second.subject = "dup".into();
    bridge(&mut vault, begin("live", std::slice::from_ref(&first)));
    let listing: Listing = vault.owner(LIST, &(), vault_place());
    let first_approval = approval(&listing.requests[0], person, vec![a]);
    let live: Link = vault.owner(APPROVE, &first_approval, vault_place());
    bridge(&mut vault, begin("pending", std::slice::from_ref(&first)));
    let seats = [first.clone(), second];
    bridge(&mut vault, register(&seats));
    let listing: Listing = vault.owner(LIST, &(), vault_place());
    let request = &listing.requests[0];
    assert!(request.residents.is_empty());
    assert!(listing.locked.contains(&a) && listing.locked.contains(&b));
    assert_refused(&mut vault, BRIDGE, begin("new", &seats));
    for project in [a, b] {
        assert_refused(
            &mut vault,
            APPROVE,
            approval(request, person, vec![project]),
        );
        let legacy = consent("pending", "dup", vec![project], None);
        assert_refused(&mut vault, BRIDGE, legacy);
    }
    assert!(bridge(&mut vault, finish("live", None)).seat.is_none());
    let token = token(&live.connection, &first, Event::Use);
    assert_refused(&mut vault, BRIDGE, token);
}

mod autosupersede_and_resident_tiles_tests {
    use super::*;
    use crate::core_body::part_a::project::{DRAFT_REVISION, REVISE, Revised};
    use core_project::Revision;

    fn begin_for(ticket: &str, client_id: &str, redirect_uri: &str, seats: &[Seat]) -> Change {
        Change::Begin(Incoming {
            registration: registration(seats),
            ticket: ticket.into(),
            client: format!("client {client_id}"),
            client_id: client_id.into(),
            redirect_uri: redirect_uri.into(),
            redirect_host: "example.test".into(),
            scope: "mcp".into(),
        })
    }

    fn ask_waiting(bench: &Bench, request: &Request) -> bool {
        ck::read_ask(&bench.view(), ck::AskId(request.ask.unwrap()))
            .unwrap()
            .0
            .state
            .is_waiting()
    }

    fn request_for<'a>(listing: &'a Listing, client_id: &str, redirect_uri: &str) -> &'a Request {
        listing
            .requests
            .iter()
            .find(|r| r.client_id == client_id && r.redirect_uri == redirect_uri)
            .expect("expected matching waiting request")
    }

    fn resident_key(tag: u8) -> core_secret::PublicKey {
        let mut stored = [tag; 33];
        stored[0] = core_secret::SIGNATURE_FORMAT;
        core_secret::PublicKey::from_stored(&stored).unwrap()
    }

    #[test]
    fn autosupersede_approve_closes_stale_waiting_for_same_client_only() {
        let mut f = Fixture::new();
        let seats = [f.seat.clone()];

        // An already-Approved request for client-a must stay untouched when a later
        // request for client-a is approved.
        f.call(
            BRIDGE,
            begin_for("a-prev", "client-a", "https://a.test/prev", &seats),
        )
        .unwrap();
        let prev = request_for(&f.list(), "client-a", "https://a.test/prev").clone();
        let prev_link = f.approve(&prev, f.user.id, f.project).unwrap();

        // Two Waiting requests for client-a with different redirect_uris + one Waiting for client-b.
        f.call(
            BRIDGE,
            begin_for("a-1", "client-a", "https://a.test/cb1", &seats),
        )
        .unwrap();
        f.call(
            BRIDGE,
            begin_for("a-2", "client-a", "https://a.test/cb2", &seats),
        )
        .unwrap();
        f.call(
            BRIDGE,
            begin_for("b-1", "client-b", "https://b.test/cb", &seats),
        )
        .unwrap();

        let before = f.list();
        assert_eq!(before.requests.len(), 3);
        let req_a1 = request_for(&before, "client-a", "https://a.test/cb1").clone();
        let req_a2 = request_for(&before, "client-a", "https://a.test/cb2").clone();
        let req_b1 = request_for(&before, "client-b", "https://b.test/cb").clone();
        assert!(ask_waiting(&f.bench, &req_a1));
        assert!(ask_waiting(&f.bench, &req_a2));
        assert!(ask_waiting(&f.bench, &req_b1));

        let link_a2 = f.approve(&req_a2, f.user.id, f.project).unwrap();

        // Approving a-2 closes both a-2's ask and stale a-1's ask, while leaving b-1 open.
        assert!(!ask_waiting(&f.bench, &req_a1));
        assert!(!ask_waiting(&f.bench, &req_a2));
        assert!(ask_waiting(&f.bench, &req_b1));

        let after = f.list();
        assert_eq!(after.requests.len(), 1);
        assert_eq!(after.requests[0].request, req_b1.request);

        // Superseded a-1 refuses APPROVE and DENY, reports ready, and finishes with connection: None.
        assert_eq!(
            f.approve(&req_a1, f.user.id, f.project)
                .err()
                .expect("expected refusal")
                .word,
            REFUSED
        );
        assert_eq!(
            f.call(
                DENY,
                Deny {
                    request: req_a1.request.clone(),
                },
            )
            .unwrap_err()
            .word,
            REFUSED
        );
        let status_a1: Reply = decode(
            &f.call(
                STATUS,
                Probe {
                    ticket: Some("a-1".into()),
                },
            )
            .unwrap(),
        );
        assert!(status_a1.ready);
        let finished_a1 = f.finish("a-1", None).unwrap();
        assert!(finished_a1.ready);
        assert!(finished_a1.connection.is_none());

        // Approved a-2 and already-Approved a-prev remain deliverable; client-b stays Waiting.
        assert_eq!(
            f.finish("a-2", None).unwrap().connection.as_ref(),
            Some(&link_a2.connection)
        );
        assert_eq!(
            f.finish("a-prev", None).unwrap().connection.as_ref(),
            Some(&prev_link.connection)
        );
        let status_b1: Reply = decode(
            &f.call(
                STATUS,
                Probe {
                    ticket: Some("b-1".into()),
                },
            )
            .unwrap(),
        );
        assert!(!status_b1.ready);
        assert!(ask_waiting(&f.bench, &req_b1));
        let link_b1 = f.approve(&req_b1, f.user.id, f.project).unwrap();
        assert_eq!(
            f.finish("b-1", None).unwrap().connection.as_ref(),
            Some(&link_b1.connection)
        );
    }

    #[test]
    fn autosupersede_begin_closes_prior_waiting_for_same_client_and_redirect_only() {
        let mut f = Fixture::new();
        let seats = [f.seat.clone()];

        // Already-Approved request for (client-a, cb1).
        f.call(
            BRIDGE,
            begin_for("a-approved", "client-a", "https://a.test/cb1", &seats),
        )
        .unwrap();
        let approved_req = request_for(&f.list(), "client-a", "https://a.test/cb1").clone();
        let approved_link = f.approve(&approved_req, f.user.id, f.project).unwrap();

        // Waiting requests: exact match (client-a, cb1), different redirect_uri (client-a, cb2),
        // and different client_id (client-b, cb1).
        f.call(
            BRIDGE,
            begin_for("a-cb1-old", "client-a", "https://a.test/cb1", &seats),
        )
        .unwrap();
        f.call(
            BRIDGE,
            begin_for("a-cb2", "client-a", "https://a.test/cb2", &seats),
        )
        .unwrap();
        f.call(
            BRIDGE,
            begin_for("b-cb1", "client-b", "https://a.test/cb1", &seats),
        )
        .unwrap();

        let before = f.list();
        assert_eq!(before.requests.len(), 3);
        let old_req = request_for(&before, "client-a", "https://a.test/cb1").clone();
        let diff_uri_req = request_for(&before, "client-a", "https://a.test/cb2").clone();
        let diff_client_req = request_for(&before, "client-b", "https://a.test/cb1").clone();

        // A rejected Begin (duplicate ticket) mutates nothing and does not supersede old_req.
        assert_eq!(
            f.call(
                BRIDGE,
                begin_for("a-cb1-old", "client-a", "https://a.test/cb1", &seats),
            )
            .unwrap_err()
            .word,
            REFUSED
        );
        assert!(ask_waiting(&f.bench, &old_req));
        assert_eq!(f.list().requests.len(), 3);

        // Fresh Begin for the same (client-a, cb1) supersedes old_req only.
        f.call(
            BRIDGE,
            begin_for("a-cb1-new", "client-a", "https://a.test/cb1", &seats),
        )
        .unwrap();

        assert!(!ask_waiting(&f.bench, &old_req));
        assert!(ask_waiting(&f.bench, &diff_uri_req));
        assert!(ask_waiting(&f.bench, &diff_client_req));

        let after = f.list();
        let ids: BTreeSet<&str> = after.requests.iter().map(|r| r.request.as_str()).collect();
        assert_eq!(after.requests.len(), 3);
        assert!(!ids.contains(old_req.request.as_str()));
        assert!(ids.contains(diff_uri_req.request.as_str()));
        assert!(ids.contains(diff_client_req.request.as_str()));
        let new_req = request_for(&after, "client-a", "https://a.test/cb1");
        assert_ne!(new_req.request, old_req.request);
        assert!(ask_waiting(&f.bench, new_req));

        // Superseded old_req refuses APPROVE/DENY and finishes with connection: None.
        assert_eq!(
            f.approve(&old_req, f.user.id, f.project)
                .err()
                .expect("expected refusal")
                .word,
            REFUSED
        );
        assert_eq!(
            f.call(
                DENY,
                Deny {
                    request: old_req.request.clone(),
                },
            )
            .unwrap_err()
            .word,
            REFUSED
        );
        assert!(f.finish("a-cb1-old", None).unwrap().connection.is_none());

        // Already-Approved request for the same (client-a, cb1) stays ready and deliverable.
        let status_approved: Reply = decode(
            &f.call(
                STATUS,
                Probe {
                    ticket: Some("a-approved".into()),
                },
            )
            .unwrap(),
        );
        assert!(status_approved.ready);
        assert_eq!(
            f.finish("a-approved", None).unwrap().connection.as_ref(),
            Some(&approved_link.connection)
        );
    }

    #[test]
    fn per_resident_project_eligibility_tracks_list_begin_and_revocation() {
        let (mut b, owner, root) = Bench::with_project_root();
        let resident_a = b.person("resident-a", PersonKind::Agent);
        let resident_b = b.person("resident-b", PersonKind::Agent);
        let key_a = resident_key(1);
        let key_b = resident_key(2);
        b.folded.people.bind_key(PersonId(resident_a.id), key_a);
        b.folded.people.bind_key(PersonId(resident_b.id), key_b);

        let project_a = b.start_project(owner, root, "project-a", &[PersonId(resident_a.id)]);
        let project_b = b.start_project(owner, root, "project-b", &[PersonId(resident_b.id)]);
        let project_priv = b.start_project(
            owner,
            root,
            "project-priv",
            &[PersonId(resident_a.id), PersonId(resident_b.id)],
        );
        let set_private = |b: &mut Bench, project: Id| {
            let (row, mut body) = read_entity(&b.view(), &EntityId(project)).unwrap();
            body.level = level::PRIVATE;
            let entity = RowKey::by_id(core_rows::memory::TABLE_ENTITY, project);
            b.apply(
                owner.id,
                Batch::new().put(Draft::of(entity, row.kind, row.place, &body)),
            )
            .unwrap();
        };
        set_private(&mut b, project_priv.0);

        let seat_a = Seat {
            subject: "seat-a".into(),
            key: key_a.id(),
            place: world(),
        };
        let seat_b = Seat {
            subject: "seat-b".into(),
            key: key_b.id(),
            place: world(),
        };
        let seats = [seat_a.clone(), seat_b.clone()];

        let reply: Reply = decode(
            &b.call(
                &BRIDGE,
                owner,
                world(),
                &begin_for("tiles-1", "client-a", "https://a.test/cb", &seats),
            )
            .unwrap(),
        );
        let locked_in_reply: BTreeSet<Id> = reply
            .projects
            .iter()
            .filter(|t| t.locked)
            .map(|t| t.id)
            .collect();
        assert_eq!(locked_in_reply, BTreeSet::from([root.0, project_priv.0]));
        assert_eq!(reply.residents.len(), 2);
        assert_eq!(reply.residents[0].subject, "seat-a");
        assert_eq!(reply.residents[0].projects, vec![project_a.0]);
        assert_eq!(reply.residents[1].subject, "seat-b");
        assert_eq!(reply.residents[1].projects, vec![project_b.0]);
        for r in &reply.residents {
            assert!(r.projects.iter().all(|id| !locked_in_reply.contains(id)));
        }

        let listing: Listing = decode(&b.call(&LIST, owner, world(), &()).unwrap());
        let locked_set: BTreeSet<Id> = listing.locked.iter().copied().collect();
        assert_eq!(locked_set, BTreeSet::from([root.0, project_priv.0]));
        assert_eq!(
            listing.resident_projects,
            BTreeMap::from([
                (resident_a.id.to_hex(), vec![project_a.0]),
                (resident_b.id.to_hex(), vec![project_b.0]),
            ])
        );

        // Multiple seats for the same resident deduplicate in Listing.resident_projects.
        let seat_a_project = Seat {
            subject: "seat-a-project".into(),
            key: key_a.id(),
            place: Place {
                project: Axis::One(project_a.0),
                ..world()
            },
        };
        let multi_seats = [seat_a.clone(), seat_a_project, seat_b.clone()];
        let multi_reply: Reply = decode(
            &b.call(
                &BRIDGE,
                owner,
                world(),
                &begin_for("tiles-dup", "client-a", "https://a.test/cb", &multi_seats),
            )
            .unwrap(),
        );
        assert_eq!(multi_reply.residents.len(), 3);
        assert_eq!(multi_reply.residents[0].projects, vec![project_a.0]);
        assert_eq!(multi_reply.residents[1].projects, vec![project_a.0]);
        assert_eq!(multi_reply.residents[2].projects, vec![project_b.0]);
        let multi_listing: Listing = decode(&b.call(&LIST, owner, world(), &()).unwrap());
        assert_eq!(
            multi_listing.resident_projects,
            BTreeMap::from([
                (resident_a.id.to_hex(), vec![project_a.0]),
                (resident_b.id.to_hex(), vec![project_b.0]),
            ])
        );

        // Revoke resident_a's access to project_a by removing it from the project's seats.
        let mut next: Revision = b.ask(&DRAFT_REVISION, owner, world(), &project_a);
        next.seats.members.retain(|m| *m != PersonId(resident_a.id));
        let place_a = next.place;
        b.call(&REVISE, owner, place_a, &Revised::Unsigned(next))
            .unwrap();

        let after_revoke_reply: Reply = decode(
            &b.call(
                &BRIDGE,
                owner,
                world(),
                &begin_for("tiles-2", "client-a", "https://a.test/cb", &seats),
            )
            .unwrap(),
        );
        assert_eq!(after_revoke_reply.residents[0].projects, Vec::<Id>::new());
        assert_eq!(after_revoke_reply.residents[1].projects, vec![project_b.0]);
        let after_revoke_locked: BTreeSet<Id> = after_revoke_reply
            .projects
            .iter()
            .filter(|t| t.locked)
            .map(|t| t.id)
            .collect();
        assert_eq!(
            after_revoke_locked,
            BTreeSet::from([root.0, project_priv.0, project_a.0])
        );
        for r in &after_revoke_reply.residents {
            assert!(
                r.projects
                    .iter()
                    .all(|id| !after_revoke_locked.contains(id))
            );
        }

        let after_revoke: Listing = decode(&b.call(&LIST, owner, world(), &()).unwrap());
        assert_eq!(
            after_revoke.locked.iter().copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([root.0, project_priv.0, project_a.0])
        );
        assert_eq!(
            after_revoke.resident_projects,
            BTreeMap::from([
                (resident_a.id.to_hex(), Vec::new()),
                (resident_b.id.to_hex(), vec![project_b.0]),
            ])
        );

        // Setting project_b to level::PRIVATE removes it from both Listing and Begin.
        set_private(&mut b, project_b.0);
        let after_private_reply: Reply = decode(
            &b.call(
                &BRIDGE,
                owner,
                world(),
                &begin_for("tiles-3", "client-a", "https://a.test/cb", &seats),
            )
            .unwrap(),
        );
        assert!(after_private_reply.projects.iter().all(|t| t.locked));
        assert!(
            after_private_reply
                .residents
                .iter()
                .all(|r| r.projects.is_empty())
        );
        let after_private: Listing = decode(&b.call(&LIST, owner, world(), &()).unwrap());
        assert_eq!(
            after_private
                .locked
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([root.0, project_priv.0, project_a.0, project_b.0])
        );
        assert_eq!(
            after_private.resident_projects,
            BTreeMap::from([
                (resident_a.id.to_hex(), Vec::new()),
                (resident_b.id.to_hex(), Vec::new()),
            ])
        );
    }

    #[test]
    fn per_resident_non_owner_list_returns_default_empty_resident_projects() {
        let mut f = Fixture::new();
        f.begin("non-owner-check");
        let owner_listing = f.list();
        assert_eq!(
            owner_listing.resident_projects,
            BTreeMap::from([(f.user.id.to_hex(), vec![f.project])])
        );

        let raw = f.bench.call(&LIST, f.user, world(), &()).unwrap();
        assert_eq!(
            raw.output,
            postcard::to_allocvec(&Listing::default()).unwrap()
        );
        let decoded: Listing = decode(&raw);
        assert!(decoded.endpoint.is_none());
        assert!(decoded.connections.is_empty());
        assert!(decoded.requests.is_empty());
        assert!(decoded.locked.is_empty());
        assert!(decoded.resident_projects.is_empty());
    }
}
