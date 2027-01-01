use super::*;
use core_grant::{
    Change as GrantChange, ChangeSet, Circle, CircleRef, Limit, LimitKind, Membership,
};
use core_pack_api::BodyForm;
use core_scope::disclosure::{DisclosureProfile::MeetAllReaders, Tier};
use core_scope::log::History;
use core_setting::SettingPlace;

#[test]
fn only_an_unaccompanied_pack_sees_its_own_private_rows_and_documents() {
    use core_rows::memory::{EntityBody, MemoryCalls, TABLE_ENTITY};
    use core_rows::readers::Readers;
    use core_rows::store::{DocumentForm, ReaderRule, Want};

    let kind = n("notes.private_note");
    let mut notes = notes();
    notes.kinds.push(
        KindDecl::new(
            kind.clone(),
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        )
        .read_by(ReaderRule::Holders),
    );
    let mut mail = mail();
    mail.body = BodyForm::Compiled;
    mail.verbs
        .push(VerbDecl::read(n("mail.run"), n("mail.in"), n("mail.out")));
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let bob = p.person("bob");
    let mut db = TestStore::open(bob, &core_declaration(), &[notes.clone(), mail.clone()]);
    db.apply_at(core_setting::first_commit(&db.tables.keys), "settings", 5);
    let w = world("a");
    let own = pack_holder(&notes.name);
    let foreign = pack_holder(&mail.name);
    for decl in [notes, mail] {
        p.give(
            pack_holder(&decl.name),
            &[powers::READ, n("notes.list"), n("notes.show")],
            Reach::At(w),
        );
        db.install(&decl, w, None);
        db.apply(
            core_pack::lift_hold(&db.store.snapshot(), &decl.name, w).unwrap(),
            "lift hold",
        );
    }
    p.give(p.holder("cy"), &[powers::READ], Reach::At(w));
    let spec = db.tables.kinds.get(&kind).unwrap().clone();
    let mut seed = |label: &str, text: &str, when: u64| {
        let entity = core_memory::entity_id(&kind, &when.to_be_bytes());
        let mut body = EntityBody::new(kind.clone(), label);
        body.level = level::PRIVATE;
        let cx = WriteContext {
            writer: Writer {
                id: bob.0,
                class: WriterClass::Human,
            },
            at: Moment(when),
        };
        let mut batch =
            core_memory::put_entity(&db.store.snapshot(), &spec, &cx, entity, w, &body, &[])
                .unwrap();
        for want in &mut batch.wants {
            if let Want::Put(row) = want {
                row.readers = Some(Readers::named([bob.0]));
            }
        }
        db.apply_at(batch, label, when);
        let edit = core_memory::DocumentChange {
            offset: 0,
            remove: 0,
            insert: text.into(),
            source: Source::UserStated,
            written_from: vec![],
        };
        let change = core_memory::edit_document(
            &db.store.snapshot(),
            &spec,
            &WriteContext {
                at: Moment(when + 1),
                ..cx
            },
            entity,
            edit,
        )
        .unwrap();
        db.apply_at(change, "edit", when + 1);
        (entity, cx)
    };
    let (live, _) = seed("live", "live secret body", 10);
    let (archived, writer) = seed("archived", "archived secret body", 20);
    let archived_key = core_memory::entity_key(archived);
    let change = core_memory::archive(
        &db.store.snapshot(),
        &WriteContext {
            at: Moment(22),
            ..writer
        },
        &archived_key,
    )
    .unwrap();
    db.apply_at(change, "archive", 22);
    let read = db.read_at(&p, 100);
    let check = |view: &NarrowedView, allowed: bool| {
        let memory = view.memory();
        assert_eq!(view.get(&core_memory::entity_key(live)).is_some(), allowed);
        assert_eq!(
            memory.read_document(view, live).as_deref(),
            allowed.then_some("live secret body")
        );
        assert_eq!(
            memory.read_archived_row(view, &archived_key).is_some(),
            allowed
        );
        assert_eq!(
            memory.read_archived_document(view, archived).as_deref(),
            allowed.then_some("archived secret body")
        );
    };
    let scope = |holder: Holder| {
        Reader::Value(ScopeValue {
            reader: holder.id,
            at: Moment(100),
            sights: vec![Sight {
                place: w,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        })
    };
    let body = BodyOf::Pack(n("notes"));
    let two = NarrowedView::new(&read, body.clone(), scope(foreign), vec![scope(own)])
        .with_packs_on_the_way(&[true, true]);
    check(&two, false);
    let single =
        NarrowedView::new(&read, body, scope(own), Vec::new()).with_packs_on_the_way(&[true]);
    check(&single, true);

    let req = request(&p, "bob", "notes.list", ActInput::default());
    for caller in [foreign, own] {
        let origin = nested(vec![caller, own], None);
        let call = call_from(&read, &req, &origin).unwrap();
        if caller == foreign {
            assert_eq!(call.power.holders, [foreign, own]);
        }
        check(&call.view(&read), caller == own);
    }
    let req = request(
        &p,
        "bob",
        "notes.show",
        ActInput {
            audience: vec![Named::Person(p.person("cy").0)],
            ..ActInput::default()
        },
    );
    let job = Origin::Job {
        pack: n("notes"),
        job: n("notes.sweep"),
        work: id("sweep"),
    };
    let call = call_from(&read, &req, &job).unwrap();
    check(&call.view(&read), false);
}

impl People {
    fn change(&mut self, label: &str, change: GrantChange) {
        let owner = self
            .grants
            .standing_of(&self.holder(self.owner))
            .into_iter()
            .find(|g| g.role == Some(core_grant::roles::OWNER))
            .unwrap()
            .id;
        let cs = ChangeSet {
            change_set_id: id(label),
            authored_under: Some(owner),
            change,
        };
        self.fold(self.owner, cs.kind(), payload(&cs)).unwrap();
    }
    fn restrict_read(&mut self, place: Place) -> CircleRef {
        let circle = CircleRef(id("restrict-read"));
        self.change(
            "circle",
            GrantChange::Circle(Circle {
                id: circle,
                label: "restrict read".into(),
                reach: Reach::At(place),
                membership_envelope: BTreeSet::new(),
                restrictions: [powers::READ].into(),
                obligations: BTreeSet::new(),
            }),
        );
        circle
    }
    fn bind(&mut self, subject: Holder, circle: CircleRef) {
        self.change(
            "bind",
            GrantChange::Bind(Membership {
                subject,
                circle,
                pin: None,
                expires: None,
                timed_release: false,
            }),
        );
    }
}

fn admits(read: &ReadState, reader: &Reader, place: Place) -> bool {
    reader.admits_at_in(Some(&read.snapshot), &place, Moment(20), level::PRIVATE)
}

#[test]
fn project_narrowing_limits_circles_and_pause_preserve_unrelated_sights() {
    let mut p = People::new(&["ann", "bob", "cy", "dave", "d1", "d2"], &["bot"]);
    let [ann, bob, cy, dave, bot, d1, d2] =
        ["ann", "bob", "cy", "dave", "bot", "d1", "d2"].map(|name| p.holder(name));
    let mut db = TestStore::new(&p, &delegation_core(), &[notes(), mail()]);
    let a = world("a");
    let b = world("b");
    let parent = ProjectId(id("parent"));
    let child = ProjectId(id("child"));
    let branch = project_place(a, parent);
    let nested = project_place(a, child);
    let sub = project_place(a, ProjectId(id("limited")));
    db.owner_project(&p, parent, branch, &[], 10);
    db.owner_project(&p, child, nested, &[parent], 11);
    let g = p.give(bob, &[powers::READ], Reach::At(branch));
    p.give(bob, &[n("notes.write")], Reach::At(branch));
    p.give(bob, &[powers::READ], Reach::At(b));
    p.narrow(g, nested, powers::READ);
    p.give(cy, &[powers::READ], Reach::Vault);
    p.people.put_out(&p.person("cy"));
    for place in [a, b] {
        p.give(dave, &[powers::READ], Reach::At(place));
    }
    let circle = p.restrict_read(sub);
    p.bind(dave, circle);
    db.pause_after(50);
    let grant = p.give(bot, &[powers::READ], Reach::At(b));
    db.last_use(grant, a, 10);

    p.give(bob, &[powers::READ], Reach::At(a));
    for (label, subject, kind) in [
        ("limit bob", bob, LimitKind::Deny),
        (
            "limit ann",
            ann,
            LimitKind::Restrict {
                removes: [powers::READ].into(),
            },
        ),
    ] {
        p.change(
            label,
            GrantChange::Block(Limit {
                subject,
                reach: Reach::At(sub),
                kind,
                expires: None,
            }),
        );
    }
    let read = db.read_at(&p, 100);
    let scope = |holder| scope_of(&read, &holder, read.folded.role_value());
    assert!(matches!(scope(cy), Reader::Value(v) if v.sights.is_empty()));
    assert!(!matches!(
        scope(ann),
        Reader::Everything { .. } | Reader::EveryWorld { .. }
    ));
    for (who, place, expected) in [
        (bob, branch, false),
        (bob, sub, false),
        (bob, b, true),
        (ann, sub, false),
        (dave, a, false),
        (dave, b, true),
        (bot, b, false),
    ] {
        assert_eq!(
            admits(&read, &scope(who), place),
            expected,
            "{who:?} at {place:?}"
        );
    }
    let mut fresh = read.clone();
    fresh.times.recording = Moment(50);
    assert!(admits(
        &fresh,
        &scope_of(&fresh, &bot, fresh.folded.role_value()),
        b
    ));

    // Unrefreshed folded policy must not override the live role table.
    for place in [b, nested] {
        p.give(d1, &[powers::READ, powers::GIVE], Reach::At(place));
        p.delegate("d1", d2, &[powers::READ], Reach::At(place));
    }
    for (vault, project) in [(0, None), (1, None), (1, Some(0)), (1, Some(1))] {
        db.hops(SettingPlace::Vault, vault);
        if let Some(value) = project {
            db.hops(SettingPlace::Project(parent.0), value);
        }
        let mut read = db.read(&p);
        read.times.recording = Moment(50);
        let roles = role_table_in_force(&read, &ParentChain::alone(b)).unwrap();
        assert_eq!(admits(&read, &scope_of(&read, &d2, &roles), b), vault > 0);
        assert_sight(&read, d2, b, vault > 0);
        assert_sight(&read, d2, nested, project.unwrap_or(vault) > 0);
    }
}

fn named_reader(read: &ReadState, who: Id) -> Reader {
    readers_of(read, &[Named::Person(who)], read.folded.role_value(), &[])
        .pop()
        .unwrap()
}

fn assert_blind(read: &ReadState, who: Id) {
    assert_eq!(
        named_reader(read, who),
        Reader::Value(ScopeValue::nothing(who, read.times.authority))
    );
}

#[test]
fn only_active_packs_in_tables_or_catalogue_can_read_as_room_and_thread_members() {
    use core_pack::catalogue::{KIND_CATALOGUE, row_key};
    let mut p = People::new(&["ann", "bob", "cy"], &[]);
    let ann = p.person("ann");
    let bob = p.person("bob");
    let cy = p.person("cy");
    let unknown = id("unknown");
    let a = world("a");
    let b = world("b");
    let place = Place {
        facet: Axis::One(id("room")),
        ..a
    };
    let thread = Place {
        facet: Axis::One(id("thread")),
        ..a
    };
    let mut db = TestStore::new(&p, &room_declaration(), &[notes(), mail()]);
    p.give(Holder::person(bob), &[powers::READ], Reach::At(a));
    p.give(Holder::person(cy), &[powers::READ], Reach::Vault);
    p.people.put_out(&cy);
    let pack = |name| pack_holder(&n(name));
    let extra = |name| Declaration::new(n(name), Version::new(1, 0, 0));
    let mut candidate = extra("candidate");
    candidate.body = BodyForm::Compiled;
    for decl in [mail(), extra("extra"), notes(), candidate, extra("removed")] {
        let grant = p.give(pack_holder(&decl.name), &[powers::READ], Reach::At(a));
        db.install(&decl, a, Some(grant));
    }
    db.apply(
        core_pack::remove(&db.store.snapshot(), &n("removed"), a).unwrap(),
        "remove",
    );
    for label in ["ghost", "removed", "corrupt", "misfiled"] {
        p.give(pack(label), &[powers::READ], Reach::At(a));
    }
    let mail_raw = db.store.snapshot().get(&row_key(&n("mail"))).unwrap().body;
    let catalogue = |label, bytes| Draft::new(row_key(&n(label)), KIND_CATALOGUE, a, bytes);
    db.apply(
        Batch::new()
            .put(catalogue("corrupt", vec![0xff, 0x00, 0xde, 0xad]))
            .put(catalogue("misfiled", mail_raw)),
        "broken rows",
    );

    let active = [pack("mail"), pack("extra")];
    let inactive = [
        "notes",
        "candidate",
        "removed",
        "ghost",
        "corrupt",
        "misfiled",
    ]
    .map(pack);
    let actor = human(ann);
    let mut all = room(id("room"), place, ann, &[]);
    let ids = [bob.0, cy.0, unknown]
        .into_iter()
        .chain(active.iter().chain(&inactive).map(|h| h.id));
    for (i, who) in ids.enumerate() {
        all = all
            .add(&actor, who, History::Full, None, Moment(16 + i as u64))
            .unwrap()
            .roster;
    }
    db.room(&all);
    let mail = pack("mail");
    let private = PrivateThread::start(id("thread"), all.room(), thread, &actor, Moment(30))
        .unwrap()
        .roster
        .add(&actor, bob.0, History::Full, Moment(31))
        .unwrap()
        .roster
        .add(&actor, mail.id, History::Full, Moment(32))
        .unwrap()
        .roster;
    db.thread(&private);
    let initial = db.read_at(&p, 100);
    let roles = role_table_in_force(&initial, &ParentChain::alone(a)).unwrap();
    for who in [bob.0, cy.0, unknown] {
        assert_eq!(
            named_reader(&initial, who),
            scope_of(&initial, &Holder::person(PersonId(who)), &roles)
        );
    }
    assert!(admits(&initial, &named_reader(&initial, bob.0), a));
    for who in [cy.0, unknown] {
        assert_blind(&initial, who);
    }
    for (holders, enabled) in [(&active[..], true), (&inactive[..], false)] {
        for &holder in holders {
            let resolved = if enabled {
                holder
            } else {
                Holder::person(PersonId(holder.id))
            };
            let reader = named_reader(&initial, holder.id);
            assert_eq!(reader, scope_of(&initial, &resolved, &roles));
            assert_eq!(
                admits(&initial, &scope_of(&initial, &holder, &roles), a),
                enabled
            );
            assert_sight(&initial, holder, a, enabled);
            assert!(!matches!(reader, Reader::Everything { .. }));
            assert_eq!(admits(&initial, &reader, a), enabled);
            assert!(!admits(&initial, &reader, b));
            if !enabled {
                assert_blind(&initial, holder.id);
            }
        }
    }
    // A known person takes precedence over a pack carrying the same id.
    let mut people = p.people.clone();
    let alias = PersonId(mail.id);
    people.admit(alias, core_people::PersonKind::Human);
    let collision = db.read_as(&people, &p.grants);
    let reader = named_reader(&collision, mail.id);
    assert_eq!(reader, scope_of(&collision, &Holder::person(alias), &roles));
    assert!(!admits(&collision, &reader, a));
    people.put_out(&alias);
    assert_blind(&db.read_as(&people, &p.grants), mail.id);

    let subscription = project_audience(&initial, &thread, &[], MeetAllReaders);
    let row = Shown {
        written: Moment(40),
        ..shown("thread", thread, level::PRIVATE)
    };
    let deliver = |read: &ReadState| {
        revalidate_projected_audience_with_clamp(
            read,
            &subscription,
            &thread,
            &[],
            read.folded.role_value(),
            &[],
            &[row],
            None,
            Tier::B,
        )
    };
    assert!(deliver(&initial).unwrap().1.admitted);
    db.apply_at(
        core_pack::switch_off(&db.store.snapshot(), &n("mail"), a).unwrap(),
        "off",
        45,
    );
    let suspended = db.read_at(&p, 100);
    assert_blind(&suspended, mail.id);
    assert_eq!(
        deliver(&suspended).unwrap_err().word,
        core_scope::words::AUDIENCE_REVOKED
    );
    db.apply_at(
        core_pack::switch_on(&db.store.snapshot(), &n("mail"), a).unwrap(),
        "on",
        50,
    );
    let resumed = db.read_at(&p, 100);
    assert!(admits(&resumed, &named_reader(&resumed, mail.id), a));
    assert_eq!(
        deliver(&resumed).unwrap_err().word,
        core_scope::words::AUDIENCE_REVOKED
    );
    for dest in [place, thread] {
        let first = audience_epoch(&initial, &dest);
        let off = audience_epoch(&suspended, &dest);
        let restored = audience_epoch(&resumed, &dest);
        assert_ne!(off, first);
        assert_ne!(restored, off);
        assert_ne!(restored, first);
    }

    let circle = p.restrict_read(a);
    let before = db.read_at(&p, 100);
    p.bind(mail, circle);
    let bound = db.read_at(&p, 100);
    assert!(!admits(&bound, &named_reader(&bound, mail.id), a));
    for dest in [place, thread] {
        assert_ne!(
            audience_epoch(&before, &dest),
            audience_epoch(&bound, &dest)
        );
    }
    db.apply_at(
        core_pack::remove(&db.store.snapshot(), &n("mail"), a).unwrap(),
        "remove",
        55,
    );
    let removed = db.read_at(&p, 100);
    assert_ne!(
        audience_epoch(&bound, &place),
        audience_epoch(&removed, &place)
    );
    assert_blind(&removed, mail.id);

    db.apply_at(
        core_pack::switch_off(&db.store.snapshot(), &n("extra"), a).unwrap(),
        "off",
        60,
    );
    let off = db.read_at(&p, 100);
    assert_ne!(
        audience_epoch(&removed, &place),
        audience_epoch(&off, &place)
    );
    assert_blind(&off, pack("extra").id);

    // A malformed catalogue entry also denies a registered pack with an independent grant.
    p.give(pack("notes"), &[powers::READ], Reach::At(a));
    db.apply(
        Batch::new().put(catalogue("notes", vec![1, 2, 3])),
        "corrupt notes",
    );
    let corrupt = db.read(&p);
    let role = role_table_in_force(&corrupt, &ParentChain::alone(a)).unwrap();
    for holder in inactive {
        assert!(!admits(&corrupt, &scope_of(&corrupt, &holder, &role), a));
        assert_sight(&corrupt, holder, a, false);
    }
}
