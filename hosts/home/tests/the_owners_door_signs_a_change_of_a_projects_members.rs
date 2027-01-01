use core_gate::core_body::part_a::project::Revised;
use core_pack_api::base::hex;
use core_people::PersonId;
use core_project::moves::project_of_card;
use core_project::{ProjectId, Seats};
use host_node::door::{self, NOT_THE_OWNERS_SIDE};
use proofs_host::program::{Home, Seat, output, read, shown, text, wait_for, word};
use serde_json::{Value, json};

#[track_caller]
fn frame(home: &Home, params: Value) -> Value {
    let mut reply = home.ask("project_frame", params);
    assert!(reply["result"].is_object(), "{}", shown(&reply));
    let result = reply["result"].take();
    assert!(result["place"].is_object());
    assert!(result["project"].is_string());
    if result.as_object().unwrap().len() == 3 {
        assert!(result["args_raw"].is_string());
    }
    result
}

fn root(home: &Home) -> Value {
    let root = frame(home, json!({}));
    assert_eq!(root.as_object().unwrap().len(), 2);
    assert_eq!(root["place"]["project"], "Whole");
    root
}

#[track_caller]
fn refused(reply: Value, expected: &str) {
    assert!(reply.get("result").is_none(), "{reply}");
    assert_eq!(word(&reply), expected, "{reply}");
}

fn not_owner(home: &Home, params: Value) {
    let reply = door::ask(&home.seats, "project_frame", &params).expect("seats door answers");
    refused(reply, NOT_THE_OWNERS_SIDE);
}

#[track_caller]
fn submit(home: &Home, frame: &Value, actor: Option<&Seat>) -> Value {
    let params = json!({
        "verb":"project.revise", "place":frame["place"],
        "args_raw":frame["args_raw"], "call":door::fresh_name(),
    });
    let call = || match actor {
        Some(seat) => home.tell_as(seat, params.clone()),
        None => home.ask("call", params.clone()),
    };
    let reply = call();
    if actor.is_some() {
        assert_eq!(reply["result"]["answer"], "held", "{}", shown(&reply));
    }
    if reply["result"]["answer"] != "held" {
        return reply;
    }
    home.confirm_the_open_ask();
    wait_for("project.revise", || {
        Some(call()).filter(|r| r["result"]["answer"] != "held")
    })
}

struct Child<'a> {
    home: &'a Home,
    place: Value,
    id: Value,
    parent: ProjectId,
}

impl<'a> Child<'a> {
    fn new(home: &'a Home, name: &str) -> Self {
        let place = home.start_project(name);
        let id = place["project"]["One"].clone();
        let child = Self {
            home,
            place,
            id,
            parent: read(&root(home)["project"]),
        };
        assert_eq!(child.seats(), child.expected(&[], None));
        child
    }

    fn seats(&self) -> Seats {
        read(
            &self
                .home
                .owner_at(&self.place, "project.read_seats", self.id.clone()),
        )
    }

    fn expected(&self, members: &[&Seat], lead: Option<&Seat>) -> Seats {
        let mut members: Vec<PersonId> = members.iter().map(|s| read(&s.id)).collect();
        members.sort();
        Seats {
            lead: lead.map(|s| read(&s.id)),
            board: vec![read(self.home.first_person())],
            members,
            parents: vec![self.parent],
        }
    }

    fn request(&self, mut changes: Value) -> Value {
        changes["project"] = self.id.clone();
        changes
    }

    #[track_caller]
    fn deny(&self, changes: Value, why: &str) {
        let before = self.seats();
        refused(self.home.ask("project_frame", self.request(changes)), why);
        assert_eq!(self.seats(), before);
    }

    #[track_caller]
    fn signed(&self, changes: Value, expected: &Seats) -> Value {
        let before = self.seats();
        let f = frame(self.home, self.request(changes));
        assert_eq!(f.as_object().unwrap().len(), 3);
        assert_eq!(f["project"], self.id);
        assert_eq!(f["place"], self.place);
        let raw = hex::decode_vec(text(&f["args_raw"])).expect("hex signed frame");
        let Revised::Signed(signed) = postcard::from_bytes(&raw).expect("revision") else {
            panic!("unsigned revision in a rooted vault")
        };
        assert_eq!(signed.signer, read(self.home.first_person()));
        assert_eq!(signed.body.project, read(&self.id));
        assert_eq!(signed.body.place, read(&self.place));
        assert_eq!(&signed.body.seats, expected);
        assert_eq!(self.seats(), before, "signing changed the project");
        f
    }

    #[track_caller]
    fn revise(&self, changes: Value, members: &[&Seat], lead: Option<&Seat>) {
        let next = self.expected(members, lead);
        let frame = self.signed(changes, &next);
        output(submit(self.home, &frame, None));
        assert_eq!(self.seats(), next);
    }
}

fn put_out(home: &Home, seat: &Seat) {
    home.owner("people.put_out", json!({"person":seat.id,"how":"Remove"}));
}

#[test]
fn a_signed_membership_change_requires_its_actor_and_current_head() {
    let home = Home::with(&[]);
    let [alice, bob] = ["alice", "bob"].map(|s| home.seat(s));
    let p = Child::new(&home, "orchard");
    let next = p.expected(&[&alice], None);
    let add = p.signed(json!({"add_members":[alice.id]}), &next);
    let bob_only = json!({"add_members":[bob.id]});
    let stale = p.signed(bob_only.clone(), &p.expected(&[&bob], None));

    home.member_at(&alice, &p.place);
    assert_eq!(
        word(&submit(&home, &add, Some(&alice))),
        "gate.signer_not_actor"
    );
    assert_eq!(p.seats(), p.expected(&[], None));
    output(submit(&home, &add, None));
    assert_eq!(p.seats(), next);
    assert_eq!(word(&submit(&home, &stale, None)), "project.not_on_head");
    assert_eq!(p.seats(), next);
    p.revise(bob_only, &[&alice, &bob], None);
}

#[test]
fn one_frame_adds_removes_and_changes_lead_only_in_the_named_project() {
    let home = Home::with(&[]);
    let [alice, bob, carol] = ["alice", "bob", "carol"].map(|s| home.seat(s));
    let p = Child::new(&home, "orchard");
    let other = Child::new(&home, "meadow");
    p.revise(
        json!({"add_members":[alice.id,bob.id]}),
        &[&alice, &bob],
        None,
    );
    p.revise(
        json!({"remove_members":[alice.id],"lead":carol.id}),
        &[&bob],
        Some(&carol),
    );
    let both = json!({"add_members":[alice.id],"remove_members":[bob.id],"lead":alice.id});
    p.revise(both, &[&alice], Some(&alice));
    assert_eq!(other.seats(), other.expected(&[], None));
    assert!(home.owner("project.read_root_lead", Value::Null).is_null());
}

#[test]
fn a_new_member_still_needs_a_grant_and_room_roster_entry() {
    let home = Home::with(&["talk"]);
    home.never_ask();
    let alice = home.seat("alice");
    let p = Child::new(&home, "orchard");
    let draft = home.owner_at(&p.place, "project.draft_revision", p.id.clone());
    let room = &draft["home_room"];
    p.revise(json!({"add_members":[alice.id]}), &[&alice], None);
    let hello = home.post_at(&p.place, room, "welcome to the orchard", json!([]));
    let turn = home.owner_at(&p.place, "talk.turn.post", hello)["turn"].take();
    let answer = home.post_at(&p.place, room, "hello from a seated member", json!([]));
    let post = || home.call_as(&alice, &p.place, "talk.turn.post", answer.clone());
    let page = || {
        let query = json!({"room":room,"after":null,"rows":10});
        home.call_as(&alice, &p.place, "talk.read.room", query)
    };
    assert_eq!(word(&page()), "grant.missing_power");
    assert_eq!(word(&post()), "grant.missing_power");
    home.member_at(&alice, &p.place);
    assert_eq!(output(page())["turns"], json!([]));
    assert_eq!(word(&post()), "talk.not_in_room");
    let join = json!({"room":room,"who":alice.id,"history":"Full","role":null});
    home.owner_at(&p.place, "scope.add_to_room", join);
    let joined = output(page());
    assert_eq!(joined["turns"].as_array().unwrap().len(), 1);
    assert_eq!(joined["turns"][0]["turn"], turn);
    assert!(output(post())["turn"].is_string());
    assert_eq!(output(page())["turns"].as_array().unwrap().len(), 2);
}

fn propose(home: &Home, name: &str, parent: &Value, lead: Option<&Seat>) -> Value {
    let owner = home.first_person();
    let members = match lead {
        Some(s) => json!([owner, s.id]),
        None => json!([]),
    };
    let card = json!({
        "name":name, "goal":null, "lead":lead.map(|s|&s.id), "board":[owner],
        "members":members, "parents":[parent], "world":root(home)["place"]["world"],
        "slice":{"places":null,"powers":null},
    });
    let args = json!({"card":card,"shown_to":owner});
    home.owner_at(&Value::Null, "project.propose", args)
}

const ABSENT: &str = "project.not_in_vault";

#[test]
fn a_frame_from_another_side_or_for_one_put_out_is_refused() {
    let home = Home::with(&[]);
    let [alice, departed] = ["alice", "departed"].map(|s| home.seat(s));
    let p = Child::new(&home, "orchard");
    put_out(&home, &departed);
    not_owner(&home, p.request(json!({"add_members":[alice.id]})));
    for req in [
        json!({"add_members":[departed.id]}),
        json!({"lead":departed.id}),
        json!({"remove_members":[departed.id]}),
        json!({"add_members":[PersonId::of(&[b"stranger"])]}),
    ] {
        p.deny(req, ABSENT);
    }
    let card = propose(&home, "unstarted", &json!(p.parent), None);
    for project in [
        ProjectId::of(&[b"no-such-project"]),
        project_of_card(read(&card)),
    ] {
        let req = json!({"project":project,"add_members":[alice.id]});
        refused(home.ask("project_frame", req), "project.unknown_project");
    }
    for req in [
        json!({}),
        json!({"add_members":[],"remove_members":[]}),
        json!({"remove_members":[alice.id]}),
    ] {
        p.deny(req, "project.no_change");
    }
    let both = json!({"add_members":[alice.id],"remove_members":[alice.id]});
    p.deny(both, "project.malformed");
    for req in [
        p.request(json!({"board":[alice.id]})),
        p.request(json!({"add_members":[alice.id],"board":[alice.id]})),
        json!({"bytes":"deadbeef"}),
        p.request(json!({"bytes":"deadbeef"})),
    ] {
        let reply = home.ask("project_frame", req.clone());
        assert!(
            reply.get("result").is_none() && reply.get("error").is_some(),
            "{req}: {reply}"
        );
    }
    assert_eq!(p.seats(), p.expected(&[], None));
}

#[test]
fn removing_a_departed_member_is_atomic_and_allows_subsequent_changes() {
    let home = Home::with(&[]);
    let [alice, departed, bob, carol, never] =
        ["alice", "departed", "bob", "carol", "never-seated"].map(|s| home.seat(s));
    let p = Child::new(&home, "orchard");
    let add = json!({"add_members":[alice.id,departed.id]});
    p.revise(add, &[&alice, &departed], None);
    put_out(&home, &departed);
    p.deny(json!({"add_members":[bob.id]}), ABSENT);
    put_out(&home, &never);
    for stranger in [never.id, json!(PersonId::of(&[b"never-admitted-stranger"]))] {
        p.deny(json!({"remove_members":[stranger]}), ABSENT);
        p.deny(json!({"remove_members":[departed.id,stranger]}), ABSENT);
        p.deny(
            json!({"remove_members":[departed.id],"add_members":[stranger]}),
            ABSENT,
        );
        p.deny(
            json!({"remove_members":[departed.id],"lead":stranger}),
            ABSENT,
        );
    }
    let remove = json!({"remove_members":[departed.id]});
    p.revise(remove.clone(), &[&alice], None);
    p.deny(remove, ABSENT);
    p.revise(json!({"add_members":[bob.id]}), &[&alice, &bob], None);
    p.revise(json!({"lead":carol.id}), &[&alice, &bob], Some(&carol));
}

fn root_lead(home: &Home, seat: &Seat) {
    let f = frame(home, json!({"lead":seat.id}));
    let root = root(home);
    assert_eq!(f.as_object().unwrap().len(), 3);
    assert_eq!(f["project"], root["project"]);
    assert_eq!(f["place"], root["place"]);
    output(submit(home, &f, None));
    assert_eq!(home.owner("project.read_root_lead", Value::Null), seat.id);
}

#[test]
fn a_put_out_lead_leaves_when_replaced_in_the_same_frame() {
    let home = Home::with(&[]);
    let [alice, bob, both, lead, root] =
        ["alice", "bob", "both", "lead", "root"].map(|s| home.seat(s));
    let p = Child::new(&home, "orchard");
    let seed = json!({"add_members":[alice.id,both.id],"lead":both.id});
    p.revise(seed, &[&alice, &both], Some(&both));
    put_out(&home, &both);
    p.deny(json!({"remove_members":[both.id]}), ABSENT);
    p.deny(json!({"lead":bob.id}), ABSENT);
    p.revise(
        json!({"remove_members":[both.id],"lead":bob.id}),
        &[&alice],
        Some(&bob),
    );
    let q = Child::new(&home, "meadow");
    q.revise(
        json!({"add_members":[alice.id],"lead":lead.id}),
        &[&alice],
        Some(&lead),
    );
    put_out(&home, &lead);
    q.deny(json!({"remove_members":[lead.id],"lead":bob.id}), ABSENT);
    q.revise(json!({"lead":bob.id}), &[&alice], Some(&bob));
    root_lead(&home, &root);
    put_out(&home, &root);
    root_lead(&home, &bob);
}

#[test]
fn owners_door_frames_and_starts_nested_subproject_under_existing_child() {
    let home = Home::with(&[]);
    let root = root(&home);
    let division = Child::new(&home, "division");
    let owner = home.first_person();
    for (name, parent, place) in [
        ("atelier", &root["project"], &root["place"]),
        ("squad", &division.id, &division.place),
    ] {
        let lead = home.seat(name);
        let rooms = || home.owner_at(&root["place"], "scope.read_rooms", Value::Null);
        let before = rooms().as_array().unwrap().len();
        let card = propose(&home, name, parent, Some(&lead));
        let params = json!({"card":card});
        not_owner(&home, params.clone());
        let start = || {
            let f = frame(&home, params.clone());
            assert_eq!(f.as_object().unwrap().len(), 3);
            assert_eq!(f["place"]["project"], json!({"One":f["project"]}));
            assert_eq!(f["place"]["world"], root["place"]["world"]);
            let call = json!({
                "verb":"project.start","args_raw":f["args_raw"],"call":door::fresh_name(),
            });
            (f, call)
        };
        let (f, call) = start();
        assert_eq!(
            rooms().as_array().unwrap().len(),
            before,
            "frame created a room"
        );
        let started = output(home.ask("call", call));
        let project = &f["project"];
        let here = &f["place"];
        assert_eq!(started["project"], *project);
        let room = &started["home_room"];
        assert!(room.is_string());
        let seats: Seats = read(&home.owner_at(here, "project.read_seats", project.clone()));
        let mut members: Vec<PersonId> = vec![read(owner), read(&lead.id)];
        members.sort();
        assert_eq!(
            seats,
            Seats {
                lead: Some(read(&lead.id)),
                board: vec![read(owner)],
                members,
                parents: vec![read(parent)],
            }
        );
        let after = rooms();
        let list = after.as_array().unwrap();
        assert_eq!(list.len(), before + 1);
        assert!(
            list.iter()
                .any(|r| r["room"] == *room && r["place"] == *here)
        );
        let link = json!({"room":room,"project":project});
        let linked = home.owner_at(here, "scope.link_room_project", link);
        assert_eq!(linked["room"], *room);
        assert_eq!(linked["project"], *project);

        let children = home.owner_at(place, "project.read_children", parent.clone());
        let kids = children.as_array().unwrap();
        if parent == &division.id {
            let chain = home.owner_at(here, "project.read_parent_chain", project.clone());
            let expected = json!([[0, here], [1, place], [2, root["place"]]]);
            assert_eq!(chain["ancestors"], expected);
            assert_eq!(kids.len(), 1);
        }
        let child = kids
            .iter()
            .find(|kid| kid["project"] == *project)
            .expect("listed child");
        assert_eq!(child["name"], name);
        assert_eq!(child["lead"], lead.id);
        assert_eq!(child["home_room"], *room);
        let (again, call) = start();
        assert_eq!(again["project"], *project);
        assert_eq!(again["place"], *here);
        assert_eq!(output(home.ask("call", call)), started);
        assert_eq!(rooms().as_array().unwrap().len(), before + 1);
    }
    root_lead(&home, &home.seat("root-lead"));
}
