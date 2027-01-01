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
        let change = Change::Finish {
            ticket: ticket.into(),
            deny: false,
            consent,
        };
        self.call(BRIDGE, change).map(|a| decode(&a))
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
        let approval = Approve {
            request: request.request.clone(),
            person,
            projects: vec![project],
            length: Length::Week,
        };
        self.call(APPROVE, approval).map(|a| decode(&a))
    }

    fn event(&mut self, connection: &str, event: Event) -> Result<Reply, Refusal> {
        self.call(
            BRIDGE,
            Change::Token {
                connection: connection.into(),
                seat: self.seat.clone(),
                event,
            },
        )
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
    let edit = |project, length| Edit {
        connection: link.connection.clone(),
        projects: vec![project],
        length,
    };
    assert!(f.call(UPDATE, edit(f.root, Length::Week)).is_err());
    f.call(UPDATE, edit(f.project, Length::Unlimited)).unwrap();
    assert_eq!(f.list().connections[0].expires_at, None);
    f.call(ROTATE, &link).unwrap();
    let signed_out = &f.list().connections[0];
    assert_eq!(signed_out.state, State::SignedOut);
    assert_eq!(signed_out.length, Length::Unlimited);
    assert_eq!(signed_out.projects, vec![f.project]);
    assert!(f.event(&link.connection, Event::Use).is_err());
    assert!(f.event(&link.connection, Event::Refresh).is_err());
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
            subject: "seat".into(),
            projects: selection.projects.clone(),
            length,
            digest: Some(digest.clone()),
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
        f.call(BRIDGE, Change::Register(registration(&[seat])))
            .unwrap();
        assert!(f.list().locked.contains(&f.project));
    }
    let restored = Change::Register(registration(std::slice::from_ref(&f.seat)));
    f.call(BRIDGE, restored).unwrap();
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

fn poll(ticket: &str) -> Change {
    Change::Finish {
        ticket: ticket.into(),
        deny: false,
        consent: None,
    }
}

fn consent(ticket: &str, subject: &str, projects: Vec<Id>, digest: Option<&str>) -> Change {
    Change::Finish {
        ticket: ticket.into(),
        deny: false,
        consent: Some(Browser {
            subject: subject.into(),
            projects,
            length: Length::default(),
            digest: digest.map(str::to_owned),
        }),
    }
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
        assert_eq!(bridge(&mut vault, poll(ticket)).seat.as_ref(), Some(seat));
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
    let token = |event| Change::Token {
        connection: connection.clone(),
        seat: seat_a.clone(),
        event,
    };
    let edit = |project| Edit {
        connection: connection.clone(),
        projects: vec![project],
        length: Length::Week,
    };
    let register = |seats: &[Seat]| Change::Register(registration(seats));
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
    let edit = Edit {
        connection: connection.clone(),
        projects: vec![a],
        length: Length::Week,
    };
    vault.owner::<_, ()>(UPDATE, &edit, vault_place());
    let token = Change::Token {
        connection,
        seat: seat_a,
        event: Event::Refresh,
    };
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
    bridge(&mut vault, Change::Register(registration(&seats)));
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
    assert!(bridge(&mut vault, poll("live")).seat.is_none());
    let token = Change::Token {
        connection: live.connection,
        seat: first,
        event: Event::Use,
    };
    assert_refused(&mut vault, BRIDGE, token);
}
