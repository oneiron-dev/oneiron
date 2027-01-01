use core_pack_api::base::fingerprint::{Id, Purpose};
use proofs_host::program::{Home, Seat, note, output, text, wait_for, with, word};
use proofs_host::projects::{Project, Projects};
use proofs_host::shows;
use serde_json::{Value, json};

const APPROVE: &str = "notes.approve";
const CONDUCT: &str = "conduct";
const OBSERVATION: &str = "observation";

fn kind<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|one| one["kind"] == name)
        .unwrap_or_else(|| panic!("missing {name} in {list}"))
}

#[test]
fn a_fresh_vault_lists_the_conduct_kind_and_no_note_of_it() {
    let home = Home::with(&["notes"]);
    let kinds = home.owner("notes.kind.list", json!({}));
    shows!(kind(&kinds,CONDUCT),{"shipped":true,"seal":"granted"});
    for name in [
        "scratchpad",
        "observation",
        "handoff",
        "research",
        "reflection",
        "diary",
    ] {
        assert_eq!(kind(&kinds, name)["seal"], "writer");
    }
    for query in [
        json!({"kind":CONDUCT}),
        json!({"kind":CONDUCT,"approved_only":true}),
    ] {
        assert_eq!(home.owner("notes.list", query), json!([]));
    }
}

struct Notes<'a> {
    home: &'a Projects,
    place: &'a Value,
}

impl<'a> Notes<'a> {
    fn at(home: &'a Projects, p: &'a Project) -> Self {
        Self {
            home,
            place: &p.place,
        }
    }

    fn member(&self, label: &str) -> Seat {
        let seat = self.home.person(label);
        self.home.member_at(&seat, self.place);
        seat
    }

    fn approver(&self) -> Seat {
        let seat = self.member("approver");
        self.home
            .give_at(self.place, seat.holder(), &[APPROVE], json!("Ordinary"));
        seat
    }

    fn admin(&self, seat: &Seat) {
        self.home.owner(
            "grant.give_role",
            json!({
                "holder":seat.holder(),"role":"admin","reach":{"At":self.place}
            }),
        );
    }

    fn create(&self, writer: &Seat, kind: &str, title: &str, body: &str) -> Value {
        let args = note(kind, title, body, &[]);
        output(self.home.call_as(writer, self.place, "notes.create", args))["note"].take()
    }

    fn edit(&self, writer: &Seat, id: &Value, body: &str) -> Value {
        let args = json!({"note":id,"text":body});
        output(self.home.call_as(writer, self.place, "notes.edit", args))["note"].take()
    }

    fn call(&self, actor: &Seat, verb: &str, id: &Value) -> Value {
        self.home
            .call_as(actor, self.place, verb, json!({"note":id}))
    }

    fn owner(&self, verb: &str, id: &Value) -> Value {
        self.home.owner_at(self.place, verb, json!({"note":id}))
    }

    #[track_caller]
    fn cannot_seal(&self, writer: &Seat, id: &Value) {
        let answer = self.call(writer, "notes.seal", id);
        assert_eq!(word(&answer), "notes.approval_required");
        assert!(text(&answer["error"]["data"]["why"]).contains(APPROVE));
    }

    fn list(&self, viewer: &Seat, query: Value) -> Value {
        output(self.home.call_as(viewer, self.place, "notes.list", query))
    }

    fn approved(&self, viewer: &Seat, kind: &str) -> Value {
        self.list(viewer, json!({"kind":kind,"approved_only":true}))
    }

    fn draft(&self, writer: &Seat, id: &Value) {
        let all = self.list(writer, json!({"kind":CONDUCT}));
        let draft = all
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["note"] == *id)
            .expect("draft");
        shows!(draft,{
            "status":"Active","approved":false,"approved_by":null,"approved_at":null,
            "writer":writer.id,"place":self.place,
        });
        assert_eq!(self.approved(writer, CONDUCT), json!([]));
    }

    #[track_caller]
    fn held(&self, writer: &Seat, id: &Value) {
        let answer = self.call(writer, APPROVE, id);
        assert_eq!(answer["result"]["answer"], "held", "{answer}");
    }

    #[track_caller]
    fn ask(&self, who: &Seat, writer: &Seat) -> Value {
        self.home
            .asks_of_at(who, self.place)
            .into_iter()
            .find(|ask| {
                ask["verb"] == APPROVE
                    && ask["asker"] == writer.id
                    && ask["opening"]["key"] == APPROVE
            })
            .expect("a missing-power notes.approve ask")
    }

    fn no_asks(&self, seats: &[&Seat]) {
        for seat in seats {
            assert!(
                self.home.asks_of_at(seat, self.place).is_empty(),
                "{}",
                seat.id
            );
        }
    }

    #[track_caller]
    fn sealed(&self, viewer: &Seat, kind: &str, id: &Value, writer: &Seat, by: &Value) {
        let listed = wait_for("approved note", || {
            let all = self.approved(viewer, kind);
            all.as_array()
                .unwrap()
                .iter()
                .any(|one| one["note"] == *id)
                .then_some(all)
        });
        shows!(listed,[{
            "note":id,"status":"Sealed","approved":true,"writer":writer.id,
            "approved_by":by,"place":self.place
        }]);
        assert!(listed[0]["approved_at"].as_u64().is_some_and(|at| at > 0));
    }
}

#[test]
fn a_members_conduct_note_is_a_draft_until_the_owner_approves_it() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let p = home.starts("garden", "tend the beds", &lead, &[&home.root()]);
    let notes = Notes::at(&home, &p);
    let alice = notes.member("alice");
    let granter = notes.approver();
    notes.admin(&lead);
    let id = notes.create(&alice, CONDUCT, "Watering rule", "Water at dawn.");
    notes.edit(&alice, &id, "Water at dawn, never at noon.");
    let all = notes.list(&alice, json!({"kind":CONDUCT}));
    assert_eq!(all.as_array().unwrap().len(), 1);
    notes.draft(&alice, &id);
    notes.cannot_seal(&alice, &id);
    notes.held(&alice, &id);
    notes.draft(&alice, &id);
    let ask = notes.ask(&home.device, &alice);
    notes.ask(&granter, &alice);
    notes.no_asks(&[&lead, &alice]);
    let approve = json!({
        "ask":ask["ask"],"effect":ask["effect"],"reply":"ApproveOnce","proof":"HolderKey"
    });
    let denied = home.call_as(&lead, &p.place, "checkin.answer", approve);
    assert!(denied["error"].is_object(), "{denied}");
    output(home.answer_power_ask_as(&home.device, &ask, "ApproveOnce"));
    notes.sealed(&alice, CONDUCT, &id, &alice, home.first_person());
    notes.no_asks(&[&home.device, &granter]);
    let second = notes.create(&alice, CONDUCT, "Tool rule", "Clean the trowels.");
    output(notes.call(&home.device, APPROVE, &second));
    notes.no_asks(&[&home.device]);
}

#[test]
fn a_denied_or_withdrawn_conduct_approval_leaves_the_note_a_draft() {
    let home = Projects::with(&[]);
    let p = home.starts(
        "nursery",
        "raise seedlings",
        &home.person("lead"),
        &[&home.root()],
    );
    let notes = Notes::at(&home, &p);
    let granter = notes.approver();
    let [alice, bob, cara] = ["alice", "bob", "cara"].map(|s| notes.member(s));
    for (writer, body) in [
        (&alice, "Keep lights on all night."),
        (&bob, "Close vents early."),
    ] {
        let id = notes.create(writer, CONDUCT, body, body);
        notes.held(writer, &id);
        let ask = notes.ask(&home.device, writer);
        if writer.id == alice.id {
            output(home.answer_power_ask_as(&home.device, &ask, "Deny"));
        } else {
            let args = json!({"ask":ask["ask"],"why":"RunCancelled"});
            home.owner_at(&p.place, "checkin.withdraw", args);
        }
        wait_for("held act to drop", || {
            let held = output(home.call_as(writer, &p.place, "checkin.own_held_acts", Value::Null));
            (held == json!([])).then_some(())
        });
        notes.no_asks(&[&home.device]);
        notes.draft(writer, &id);
    }
    let id = notes.create(&cara, CONDUCT, "Mist rule", "Mist ferns at sunrise.");
    notes.held(&cara, &id);
    let ask = notes.ask(&granter, &cara);
    output(home.answer_power_ask_as(&granter, &ask, "ApproveOnce"));
    notes.sealed(&cara, CONDUCT, &id, &cara, &granter.id);
}

#[test]
fn a_grant_at_a_project_approves_there_only() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let p = home.starts("orchard", "grow apples", &lead, &[&home.root()]);
    let q = home.starts("vineyard", "grow grapes", &lead, &[&home.root()]);
    let orchard = Notes::at(&home, &p);
    let vineyard = Notes::at(&home, &q);
    let who = orchard.approver();
    home.member_at(&who, &q.place);
    let here = orchard.create(&who, CONDUCT, "Orchard rule", "Prune in winter.");
    let there = vineyard.create(&who, CONDUCT, "Vineyard rule", "Tie the canes.");
    assert_eq!(
        output(orchard.call(&who, APPROVE, &here))["status"],
        "Sealed"
    );
    orchard.sealed(&who, CONDUCT, &here, &who, &who.id);
    vineyard.held(&who, &there);
    assert_eq!(
        word(&orchard.call(&who, APPROVE, &there)),
        "notes.no_such_note"
    );
    assert_eq!(vineyard.approved(&who, CONDUCT), json!([]));
}

#[test]
fn an_edit_of_an_approved_note_forks_a_draft_and_its_approval_replaces_the_text() {
    let home = Projects::with(&[]);
    let p = home.starts("mill", "grind grain", &home.person("lead"), &[&home.root()]);
    let notes = Notes::at(&home, &p);
    let [alice, bob] = ["alice", "bob"].map(|s| notes.member(s));
    let original = "Sweep the floor at close.";
    let next = "Sweep and oil the stones at close.";
    let final_text = "Sweep, oil, and latch the door at close.";
    let first = notes.create(&alice, CONDUCT, "Mill rule", original);
    notes.owner(APPROVE, &first);
    let fork = notes.edit(&bob, &first, next);
    assert_ne!(fork, first);
    let view = |id| notes.owner("notes.brief.view", id);
    shows!(view(&first),{"text":original,"note":{"approved":true}});
    shows!(view(&fork),{"text":next,"note":{"approved":false,"fork_of":first}});
    notes.sealed(&alice, CONDUCT, &first, &alice, home.first_person());
    notes.edit(&bob, &fork, final_text);
    notes.held(&bob, &fork);
    notes.sealed(&alice, CONDUCT, &first, &alice, home.first_person());
    let ask = notes.ask(&home.device, &bob);
    output(home.answer_power_ask_as(&home.device, &ask, "ApproveOnce"));
    notes.sealed(&alice, CONDUCT, &fork, &bob, home.first_person());
    assert_eq!(view(&fork)["text"], final_text);
    assert_eq!(
        word(&notes.call(&home.device, "notes.brief.view", &first)),
        "notes.archived"
    );
    assert_eq!(notes.owner("notes.archived.view", &first)["text"], original);
    assert_eq!(
        word(&notes.call(&home.device, "notes.restore", &first)),
        "notes.refused_by_rule"
    );
}

#[test]
fn archive_and_restore_of_an_approved_note_need_the_approver() {
    let home = Projects::with(&[]);
    let p = home.starts(
        "bakery",
        "bake bread",
        &home.person("lead"),
        &[&home.root()],
    );
    let notes = Notes::at(&home, &p);
    let alice = notes.member("alice");
    let body = "Keep the starter fed.";
    let rule = notes.create(&alice, CONDUCT, "Starter rule", body);
    let draft = notes.create(&alice, CONDUCT, "Draft rule", "Try rye flour.");
    notes.owner(APPROVE, &rule);
    for (verb, status) in [("notes.archive", "Archived"), ("notes.restore", "Active")] {
        assert_eq!(output(notes.call(&alice, verb, &draft))["status"], status);
    }
    for (verb, status, view) in [
        ("notes.archive", "Archived", "notes.archived.view"),
        ("notes.restore", "Sealed", "notes.brief.view"),
    ] {
        assert_eq!(
            word(&notes.call(&alice, verb, &rule)),
            "notes.approval_required"
        );
        assert_eq!(notes.owner(verb, &rule)["status"], status);
        assert_eq!(notes.owner(view, &rule)["text"], body);
        if status == "Archived" {
            let query = json!({"kind":CONDUCT,"approved_only":true});
            assert_eq!(home.owner_at(&p.place, "notes.list", query), json!([]));
        }
    }
    notes.sealed(&alice, CONDUCT, &rule, &alice, home.first_person());
}

fn room(home: &Projects, p: &Project, label: &str, seat: &Seat) -> Value {
    let id = Id::of(Purpose::new("test.conduct.room"), &[label.as_bytes()]);
    let place = with(&p.place, json!({"relationship":{"One":id}}));
    home.room_at(&place, &[seat]).place
}

fn rule(home: &Projects, place: &Value, title: &str, body: &str) -> Value {
    let args = note(CONDUCT, title, body, &[]);
    let id = home.owner_at(place, "notes.create", args)["note"].take();
    home.owner_at(place, APPROVE, json!({"note":id}));
    id
}

#[track_caller]
fn inherited(home: &Projects, who: Option<&Seat>, place: &Value, expected: &[&Value]) -> Value {
    let query = json!({"kind":CONDUCT,"approved_only":true,"include_above":true});
    let list = match who {
        Some(seat) => output(home.call_as(seat, place, "notes.list", query)),
        None => home.owner_at(place, "notes.list", query),
    };
    let mut seen: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| text(&r["note"]))
        .collect();
    let mut wanted: Vec<_> = expected.iter().map(|id| text(id)).collect();
    seen.sort();
    wanted.sort();
    assert_eq!(seen, wanted, "rules inherited at {place}");
    list
}

#[test]
fn an_approved_rule_holds_in_its_room_and_child_not_its_sibling() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let p = home.starts("harbour", "run the docks", &lead, &[&home.root()]);
    let child = home.starts("lighthouse", "keep the lamp", &lead, &[&p.id]);
    let sibling = home.starts("quarry", "cut stone", &lead, &[&home.root()]);
    let alice = Notes::at(&home, &p).member("alice");
    home.member_at(&alice, &sibling.place);
    let room = room(&home, &p, "boathouse", &alice);
    let id = rule(
        &home,
        &p.place,
        "Harbour rule",
        "Check the moorings at dusk.",
    );
    home.owner_at(
        &p.place,
        "notes.create",
        note(CONDUCT, "Draft rule", "Unapproved idea.", &[]),
    );
    for who in [None, Some(&alice)] {
        for place in [&room, &child.place] {
            assert_eq!(inherited(&home, who, place, &[&id])[0]["place"], p.place);
        }
        inherited(&home, who, &sibling.place, &[]);
    }
}

#[test]
fn a_vault_top_rule_and_two_parent_rules_hold_once_down_the_graph_and_archive_at_the_top() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    home.member(&alice);
    let grand = home.starts("guild", "coordinate craft", &lead, &[&home.root()]);
    let a = home.starts("woodshop", "work timber", &lead, &[&grand.id]);
    let b = home.starts("smithy", "work iron", &lead, &[&grand.id]);
    let child = home.starts("wheelwright", "build wheels", &lead, &[&a.id, &b.id]);
    let notes = Notes::at(&home, &child);
    let approver = notes.approver();
    let bench = room(&home, &child, "spoke-bench", &alice);
    let body = "Sign the log before lighting a hearth.";
    let top = rule(&home, &home.place, "Vault-wide rule", body);
    let guild = rule(&home, &grand.place, "Guild rule", "Keep aisles clear.");
    let wood = rule(&home, &a.place, "Woodshop rule", "Sweep sawdust daily.");
    let smith = rule(&home, &b.place, "Smithy rule", "Quench hot tongs.");
    let wheel = rule(&home, &child.place, "Wheelwright rule", "True every rim.");
    let all = [&top, &guild, &wood, &smith, &wheel];
    let check = |rules: &[&Value]| {
        for who in [None, Some(&alice)] {
            for place in [&child.place, &bench] {
                inherited(&home, who, place, rules);
            }
        }
    };
    check(&all);
    let local = notes.call(&approver, "notes.archive", &top);
    assert_eq!(word(&local), "notes.no_such_note");
    let world = Notes {
        home: &home,
        place: &home.place,
    };
    assert!(world.call(&approver, "notes.archive", &top)["error"].is_object());
    world.owner("notes.archive", &top);
    check(&all[1..]);
    inherited(&home, None, &a.place, &[&guild, &wood]);
    inherited(&home, None, &b.place, &[&guild, &smith]);
    world.owner("notes.restore", &top);
    check(&all);
    assert_eq!(world.owner("notes.brief.view", &top)["text"], body);

    let root = home.root_project();
    let parent = home.starts_in(&root.place, "root-parent", "top branch", &lead, &[&root.id]);
    let child = home.starts_in(
        &root.place,
        "root-child",
        "sub branch",
        &lead,
        &[&parent.id],
    );
    let room = room(&home, &child, "root-room", &lead);
    let charter = rule(&home, &root.place, "Root rule", "Respect the charter.");
    let check = |rules: &[&Value]| {
        for place in [&child.place, &room] {
            inherited(&home, None, place, rules);
        }
    };
    check(&[&charter]);
    let root = Notes::at(&home, &root);
    root.owner("notes.archive", &charter);
    check(&[]);
    root.owner("notes.restore", &charter);
    check(&[&charter]);
}

fn register(name: &str) -> Value {
    let (extraction, level) = match name {
        OBSERVATION => ("allowed", "relationship"),
        CONDUCT => ("after_seal", "vault"),
        _ => panic!("unrecognised test kind {name}"),
    };
    json!({
        "kind":name,"name":name,"extraction":extraction,"level":level,
        "retention":"durable","archive_after_days":null,
    })
}

impl Notes<'_> {
    fn kinds(&self) -> Value {
        self.home.owner_at(self.place, "notes.kind.list", json!({}))
    }
    fn setting(&self, row: &Value, key: &str, value: Value) {
        self.home.owner_at(
            self.place,
            "setting.set_at_row",
            json!({
                "at":{"key":key,"kind":"notes.kind","row":row,"person":null},"value":value
            }),
        );
    }

    fn seal_kind(&self, name: &str, seal: &str) -> Value {
        self.home
            .owner_at(self.place, "notes.kind.register", register(name));
        let key = kind(&self.kinds(), name)["key"].clone();
        assert!(!key.is_null());
        self.setting(&key, "notes.kind.seal", json!({"Text":seal}));
        let list = self.kinds();
        shows!(kind(&list,name),{"key":key,"seal":seal});
        key
    }
}

#[test]
fn the_seal_key_on_another_kind_and_back() {
    let home = Projects::with(&[]);
    let p = home.starts(
        "foundry",
        "cast bronze",
        &home.person("lead"),
        &[&home.root()],
    );
    let notes = Notes::at(&home, &p);
    let alice = notes.member("alice");
    notes.seal_kind(OBSERVATION, "granted");
    let obs = notes.create(&alice, OBSERVATION, "Furnace check", "Crucible is sound.");
    notes.cannot_seal(&alice, &obs);
    notes.held(&alice, &obs);
    let ask = notes.ask(&home.device, &alice);
    output(home.answer_power_ask_as(&home.device, &ask, "ApproveOnce"));
    notes.sealed(&alice, OBSERVATION, &obs, &alice, home.first_person());
    assert_eq!(
        word(&notes.call(&alice, "notes.archive", &obs)),
        "notes.approval_required"
    );
    notes.owner("notes.archive", &obs);
    notes.seal_kind(CONDUCT, "writer");
    assert_eq!(kind(&notes.kinds(), OBSERVATION)["seal"], "granted");
    let id = notes.create(&alice, CONDUCT, "Open rule", "Wear gloves near the pour.");
    assert_eq!(
        output(notes.call(&alice, "notes.seal", &id))["status"],
        "Sealed"
    );
}

#[test]
fn admin_cannot_strip_shipped_kind_settings_by_archiving_its_row() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let p = home.starts("foundry", "cast bronze", &lead, &[&home.root()]);
    let notes = Notes::at(&home, &p);
    let alice = notes.member("alice");
    notes.admin(&lead);
    let obs = notes.seal_kind(OBSERVATION, "granted");
    notes.setting(&obs, "notes.kind.level", json!({"Text":"vault"}));
    notes.setting(&obs, "notes.kind.archive_after", json!({"Int":30}));
    let conduct = notes.seal_kind(CONDUCT, "writer");
    for kind in [OBSERVATION, CONDUCT] {
        let denied = home.call_as(&lead, &p.place, "notes.kind.archive", json!({"kind":kind}));
        assert_eq!(word(&denied), "notes.refused_by_rule");
    }
    let list = notes.kinds();
    shows!(kind(&list,OBSERVATION),{
        "seal":"granted","level":"vault","retention":"archive_after_days",
        "archive_after_days":30,"key":obs
    });
    shows!(kind(&list,CONDUCT),{"seal":"writer","key":conduct});
    let id = notes.create(&alice, OBSERVATION, "Temp log", "Crucible at 1100C.");
    notes.cannot_seal(&alice, &id);
}

#[test]
fn admin_registering_shipped_kind_at_project_cannot_shadow_world_settings() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let p = home.starts("foundry", "cast bronze", &lead, &[&home.root()]);
    home.member(&alice);
    let local = Notes::at(&home, &p);
    local.admin(&lead);
    let world = Notes {
        home: &home,
        place: &home.place,
    };
    let parent = world.seal_kind(OBSERVATION, "granted");
    world.setting(&parent, "notes.kind.archive_after", json!({"Int":30}));
    output(home.call_as(
        &lead,
        &p.place,
        "notes.kind.register",
        register(OBSERVATION),
    ));
    let list = local.kinds();
    let row = kind(&list, OBSERVATION);
    let key = &row["key"];
    assert!(!key.is_null());
    assert_ne!(*key, parent);
    shows!(row,{"seal":"granted","archive_after_days":30});
    let member_list = output(home.call_as(&alice, &p.place, "notes.kind.list", json!({})));
    assert_eq!(kind(&member_list, OBSERVATION)["seal"], "granted");
    let id = local.create(&alice, OBSERVATION, "Pour note", "Mould pre-heated.");
    local.cannot_seal(&alice, &id);
    local.setting(key, "notes.kind.seal", json!({"Text":"writer"}));
    shows!(kind(&local.kinds(),OBSERVATION),{"seal":"writer","archive_after_days":30});
    assert_eq!(kind(&world.kinds(), OBSERVATION)["seal"], "granted");
    assert_eq!(
        output(local.call(&alice, "notes.seal", &id))["status"],
        "Sealed"
    );
}
