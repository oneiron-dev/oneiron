//! Row `a-note-kind-can-need-a-granted-seal-and-conduct-ships-as-one`: a note kind can require a
//! granted seal (`notes.kind.seal = granted`, set only by `notes.approve`), and `conduct` ships as
//! such a kind with no stock notes. Every check goes through the public door.

use core_pack_api::base::fingerprint::{Id, Purpose};
use proofs_host::program::{Home, Seat, note, output, text, wait_for, with, word};
use proofs_host::projects::Projects;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn why(answer: &Value) -> &str {
    answer["error"]["data"]["why"]
        .as_str()
        .unwrap_or_else(|| panic!("a refusal with why: {answer}"))
}

fn ids_of(listed: &Value) -> Vec<String> {
    listed
        .as_array()
        .expect("notes.list returns an array")
        .iter()
        .map(|one| text(&one["note"]).to_owned())
        .collect()
}

fn find_kind(listed: &Value, name: &str) -> Value {
    listed
        .as_array()
        .expect("notes.kind.list returns an array")
        .iter()
        .find(|one| one["kind"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("kind {name:?} missing from {listed}"))
}

fn list_at(home: &Home, seat: Option<&Seat>, place: &Value, args: Value) -> Value {
    match seat {
        Some(who) => output(home.call_as(who, place, "notes.list", args)),
        None => home.owner_at(place, "notes.list", args),
    }
}

fn assert_held(answer: &Value, context: &str) {
    assert_eq!(
        answer["result"]["answer"], "held",
        "{context}: expected held, got {answer}"
    );
}

fn find_approve_ask(asks: &[Value], asker: &Seat) -> Value {
    asks.iter()
        .find(|ask| {
            ask["verb"] == "notes.approve"
                && ask["asker"] == asker.id
                && ask["opening"]["key"] == "notes.approve"
        })
        .cloned()
        .unwrap_or_else(|| panic!("expected notes.approve ask for {}: {asks:?}", asker.id))
}

fn wait_for_approved(
    home: &Home,
    seat: Option<&Seat>,
    place: &Value,
    kind: &str,
    note_id: &Value,
) -> Value {
    wait_for("approved note to land", || {
        let listed = list_at(
            home,
            seat,
            place,
            json!({"kind": kind, "approved_only": true}),
        );
        listed
            .as_array()?
            .iter()
            .find(|one| one["note"] == *note_id)
            .cloned()
    })
}

fn wait_for_no_held_acts(home: &Home, seat: &Seat, place: &Value) {
    wait_for("held act to drop", || {
        let held = output(home.call_as(seat, place, "checkin.own_held_acts", Value::Null));
        held.as_array().is_some_and(|a| a.is_empty()).then_some(())
    });
}

fn set_kind_seal(home: &Projects, place: &Value, register_args: Value, seal: &str) {
    let kind = text(&register_args["kind"]).to_owned();
    home.owner_at(place, "notes.kind.register", register_args);
    let kinds = home.owner_at(place, "notes.kind.list", json!({}));
    let row = find_kind(&kinds, &kind)["key"].clone();
    assert!(!row.is_null(), "registered kind {kind} has a row key");
    home.owner_at(
        place,
        "setting.set_at_row",
        json!({
            "at": {
                "key": "notes.kind.seal",
                "kind": "notes.kind",
                "row": row,
                "person": null,
            },
            "value": {"Text": seal},
        }),
    );
}

/// Proof (a): a fresh vault lists the shipped `conduct` kind (set to `granted`), and `notes.list`
/// for it hands nothing.
#[test]
fn a_fresh_vault_lists_the_conduct_kind_and_no_note_of_it() {
    let home = Home::with(&["notes"]);
    let kinds = home.owner("notes.kind.list", json!({}));
    let conduct = find_kind(&kinds, "conduct");
    assert_eq!(conduct["shipped"], json!(true));
    assert_eq!(conduct["seal"], json!("granted"));
    for writer_kind in [
        "scratchpad",
        "observation",
        "handoff",
        "research",
        "reflection",
        "diary",
    ] {
        assert_eq!(find_kind(&kinds, writer_kind)["seal"], json!("writer"));
    }
    let all = home.owner("notes.list", json!({"kind": "conduct"}));
    assert_eq!(all, json!([]));
    let approved = home.owner(
        "notes.list",
        json!({"kind": "conduct", "approved_only": true}),
    );
    assert_eq!(approved, json!([]));
}

/// Proof (b) (Design 06:48): a member writes a `conduct` note at a Project as a draft; her
/// `notes.seal` is refused naming `notes.approve`; her `notes.approve` is HELD with its ask open
/// to the Owner and to a Grant holder at that Project, and to no lead/admin without it; the
/// Owner's yes approves it with the member as writer and Owner as yes; the Owner's own
/// `notes.approve` passes with no ask.
#[test]
fn a_members_conduct_note_is_a_draft_until_the_owner_approves_it() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let granter = home.person("granter");
    let alice = home.person("alice");
    let p = home.starts("garden", "tend the beds", &lead, &[&home.root()]);
    home.member_at(&alice, &p.place);
    home.member_at(&granter, &p.place);
    home.give_at(
        &p.place,
        granter.holder(),
        &["notes.approve"],
        json!("Ordinary"),
    );
    home.owner(
        "grant.give_role",
        json!({"holder": lead.holder(), "role": "admin", "reach": {"At": p.place}}),
    );

    // Member proposes a rule and edits her own draft without waiting.
    let created = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "Watering rule", "Water at dawn.", &[]),
    ));
    let id = created["note"].clone();
    output(home.call_as(
        &alice,
        &p.place,
        "notes.edit",
        json!({"note": id, "text": "Water at dawn, never at noon."}),
    ));

    let listed = list_at(&home, Some(&alice), &p.place, json!({"kind": "conduct"}));
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let draft = &listed[0];
    assert_eq!(draft["note"], id);
    assert_eq!(draft["status"], json!("Active"));
    assert_eq!(draft["approved"], json!(false));
    assert_eq!(draft["approved_by"], Value::Null);
    assert_eq!(draft["approved_at"], Value::Null);
    assert_eq!(draft["writer"], alice.id);
    assert_eq!(draft["place"], p.place);
    assert_eq!(
        list_at(
            &home,
            Some(&alice),
            &p.place,
            json!({"kind": "conduct", "approved_only": true})
        ),
        json!([])
    );

    // Member's notes.seal is refused naming notes.approve.
    let sealed = home.call_as(&alice, &p.place, "notes.seal", json!({"note": id}));
    assert_eq!(word(&sealed), "notes.approval_required");
    assert!(
        why(&sealed).contains("notes.approve"),
        "seal refusal must name notes.approve: {}",
        why(&sealed)
    );

    // Member's notes.approve is HELD (not refused).
    let held = home.call_as(&alice, &p.place, "notes.approve", json!({"note": id}));
    assert_held(&held, "member notes.approve");

    // Still a draft while held.
    assert_eq!(
        list_at(
            &home,
            Some(&alice),
            &p.place,
            json!({"kind": "conduct", "approved_only": true})
        ),
        json!([])
    );

    // Its ask is open to the Owner and to a holder of the Grant at P, and to no lead without it.
    let owner_asks = home.asks_of_at(&home.device, &p.place);
    let owner_ask = find_approve_ask(&owner_asks, &alice);
    let granter_asks = home.asks_of_at(&granter, &p.place);
    let _granter_ask = find_approve_ask(&granter_asks, &alice);
    assert_eq!(
        home.asks_of_at(&lead, &p.place),
        Vec::<Value>::new(),
        "lead/admin without notes.approve Grant sees no ask"
    );
    assert_eq!(
        home.asks_of_at(&alice, &p.place),
        Vec::<Value>::new(),
        "asker sees no ask of her own"
    );

    // A lead/admin without the Grant cannot answer the ask even by naming its ids.
    let lead_try = home.call_as(
        &lead,
        &p.place,
        "checkin.answer",
        json!({
            "ask": owner_ask["ask"],
            "effect": owner_ask["effect"],
            "reply": "ApproveOnce",
            "proof": "HolderKey",
        }),
    );
    assert!(
        lead_try["error"].is_object(),
        "lead without Grant cannot settle the ask: {lead_try}"
    );

    // Owner's yes runs the held act: writer stays alice, approved_by is the Owner.
    output(home.answer_power_ask_as(&home.device, &owner_ask, "ApproveOnce"));
    let entry = wait_for_approved(&home, Some(&alice), &p.place, "conduct", &id);
    assert_eq!(entry["note"], id);
    assert_eq!(entry["status"], json!("Sealed"));
    assert_eq!(entry["approved"], json!(true));
    assert_eq!(entry["writer"], alice.id);
    assert_eq!(entry["approved_by"], *home.first_person());
    assert!(
        entry["approved_at"].as_u64().is_some_and(|at| at > 0),
        "approved_at must be populated: {entry}"
    );
    assert_eq!(entry["place"], p.place);
    assert!(home.asks_of_at(&home.device, &p.place).is_empty());
    assert!(home.asks_of_at(&granter, &p.place).is_empty());

    // Owner's own notes.approve passes directly with no ask.
    let second = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "Tool rule", "Clean the trowels.", &[]),
    ))["note"]
        .take();
    let direct = home.call_as(
        &home.device,
        &p.place,
        "notes.approve",
        json!({"note": second}),
    );
    assert_eq!(
        direct["result"]["answer"], "done",
        "Owner's own notes.approve passes with no ask: {direct}"
    );
    assert!(home.asks_of_at(&home.device, &p.place).is_empty());
}

/// Proof (b), second case (Design 06:48): Owner's no (`Deny`) and a withdrawn ask each leave the
/// note a draft; a holder of the `notes.approve` Grant at P answering yes approves it with the
/// member as writer and the Grant holder as yes.
#[test]
fn a_denied_or_withdrawn_conduct_approval_leaves_the_note_a_draft() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let granter = home.person("granter");
    let alice = home.person("alice");
    let bob = home.person("bob");
    let cara = home.person("cara");
    let p = home.starts("nursery", "raise seedlings", &lead, &[&home.root()]);
    for seat in [&granter, &alice, &bob, &cara] {
        home.member_at(seat, &p.place);
    }
    home.give_at(
        &p.place,
        granter.holder(),
        &["notes.approve"],
        json!("Ordinary"),
    );

    // 1. Owner's no leaves the note a draft.
    let n1 = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "No rule", "Keep lights on all night.", &[]),
    ))["note"]
        .take();
    assert_held(
        &home.call_as(&alice, &p.place, "notes.approve", json!({"note": n1})),
        "alice notes.approve",
    );
    let ask1 = find_approve_ask(&home.asks_of_at(&home.device, &p.place), &alice);
    output(home.answer_power_ask_as(&home.device, &ask1, "Deny"));
    wait_for_no_held_acts(&home, &alice, &p.place);
    assert!(home.asks_of_at(&home.device, &p.place).is_empty());

    let listed1 = list_at(&home, Some(&alice), &p.place, json!({"kind": "conduct"}));
    let draft1 = listed1
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["note"] == n1)
        .expect("n1 remains listed as draft");
    assert_eq!(draft1["status"], json!("Active"));
    assert_eq!(draft1["approved"], json!(false));
    assert_eq!(draft1["approved_by"], Value::Null);
    assert_eq!(
        list_at(
            &home,
            Some(&alice),
            &p.place,
            json!({"kind": "conduct", "approved_only": true})
        ),
        json!([])
    );

    // 2. Withdrawing the ask leaves the note a draft.
    let n2 = output(home.call_as(
        &bob,
        &p.place,
        "notes.create",
        note("conduct", "Withdrawn rule", "Close vents early.", &[]),
    ))["note"]
        .take();
    assert_held(
        &home.call_as(&bob, &p.place, "notes.approve", json!({"note": n2})),
        "bob notes.approve",
    );
    let ask2 = find_approve_ask(&home.asks_of_at(&home.device, &p.place), &bob);
    home.owner_at(
        &p.place,
        "checkin.withdraw",
        json!({"ask": ask2["ask"], "why": "RunCancelled"}),
    );
    wait_for_no_held_acts(&home, &bob, &p.place);
    assert!(home.asks_of_at(&home.device, &p.place).is_empty());
    assert_eq!(
        list_at(
            &home,
            Some(&bob),
            &p.place,
            json!({"kind": "conduct", "approved_only": true})
        ),
        json!([])
    );

    // 3. Grant holder at P answers yes on cara's held approve: cara stays writer, granter is yes.
    let n3 = output(home.call_as(
        &cara,
        &p.place,
        "notes.create",
        note("conduct", "Mist rule", "Mist ferns at sunrise.", &[]),
    ))["note"]
        .take();
    assert_held(
        &home.call_as(&cara, &p.place, "notes.approve", json!({"note": n3})),
        "cara notes.approve",
    );
    let ask3 = find_approve_ask(&home.asks_of_at(&granter, &p.place), &cara);
    output(home.answer_power_ask_as(&granter, &ask3, "ApproveOnce"));
    let approved3 = wait_for_approved(&home, Some(&cara), &p.place, "conduct", &n3);
    assert_eq!(approved3["writer"], cara.id);
    assert_eq!(approved3["approved_by"], granter.id);
    assert_eq!(
        ids_of(&list_at(
            &home,
            Some(&cara),
            &p.place,
            json!({"kind": "conduct", "approved_only": true})
        )),
        vec![text(&n3).to_owned()],
        "denied and withdrawn notes stay drafts"
    );
}

/// Proof (c): a member whose Grant names `notes.approve` at Project P approves at P and not at
/// another Project.
#[test]
fn a_grant_at_a_project_approves_there_only() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let approver = home.person("approver");
    let p = home.starts("orchard", "grow apples", &lead, &[&home.root()]);
    let q = home.starts("vineyard", "grow grapes", &lead, &[&home.root()]);
    home.member_at(&approver, &p.place);
    home.member_at(&approver, &q.place);
    home.give_at(
        &p.place,
        approver.holder(),
        &["notes.approve"],
        json!("Ordinary"),
    );

    let note_p = output(home.call_as(
        &approver,
        &p.place,
        "notes.create",
        note("conduct", "Orchard rule", "Prune in winter.", &[]),
    ))["note"]
        .take();
    let note_q = output(home.call_as(
        &approver,
        &q.place,
        "notes.create",
        note("conduct", "Vineyard rule", "Tie the canes.", &[]),
    ))["note"]
        .take();

    // Approves directly at P with no ask.
    let yes = output(home.call_as(
        &approver,
        &p.place,
        "notes.approve",
        json!({"note": note_p}),
    ));
    assert_eq!(yes["status"], json!("Sealed"));
    let listed_p = list_at(
        &home,
        Some(&approver),
        &p.place,
        json!({"kind": "conduct", "approved_only": true}),
    );
    assert_eq!(ids_of(&listed_p), vec![text(&note_p).to_owned()]);
    assert_eq!(listed_p[0]["approved_by"], approver.id);

    // At Q (where approver holds no Grant for notes.approve), it is HELD and does not approve;
    // calling at P against Q's note is refused as no such note.
    let at_q = home.call_as(
        &approver,
        &q.place,
        "notes.approve",
        json!({"note": note_q}),
    );
    assert_held(&at_q, "approver at Q without Grant");
    let cross = home.call_as(
        &approver,
        &p.place,
        "notes.approve",
        json!({"note": note_q}),
    );
    assert_eq!(word(&cross), "notes.no_such_note");

    let listed_q = list_at(
        &home,
        Some(&approver),
        &q.place,
        json!({"kind": "conduct", "approved_only": true}),
    );
    assert_eq!(listed_q, json!([]));
}

/// Proof (d): editing an approved note leaves the approved text unchanged and makes a draft fork;
/// once the Owner approves the fork, reads hand the new text as the one approved text.
#[test]
fn an_edit_of_an_approved_note_forks_a_draft_and_its_approval_replaces_the_text() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let bob = home.person("bob");
    let p = home.starts("mill", "grind grain", &lead, &[&home.root()]);
    home.member_at(&alice, &p.place);
    home.member_at(&bob, &p.place);

    let first = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "Mill rule", "Sweep the floor at close.", &[]),
    ))["note"]
        .take();
    home.owner_at(&p.place, "notes.approve", json!({"note": first}));

    // Another member edits the approved note: lands on a draft fork.
    let edited = output(home.call_as(
        &bob,
        &p.place,
        "notes.edit",
        json!({"note": first, "text": "Sweep and oil the stones at close."}),
    ));
    let fork = edited["note"].clone();
    assert_ne!(
        fork, first,
        "editing an approved note opens a new draft fork"
    );

    // Reads still hand the original approved text while the fork is a draft.
    let view_first = home.owner_at(&p.place, "notes.brief.view", json!({"note": first}));
    assert_eq!(view_first["text"], json!("Sweep the floor at close."));
    assert_eq!(view_first["note"]["approved"], json!(true));

    let view_fork = home.owner_at(&p.place, "notes.brief.view", json!({"note": fork}));
    assert_eq!(
        view_fork["text"],
        json!("Sweep and oil the stones at close.")
    );
    assert_eq!(view_fork["note"]["approved"], json!(false));
    assert_eq!(view_fork["note"]["fork_of"], first);

    let before = list_at(
        &home,
        Some(&alice),
        &p.place,
        json!({"kind": "conduct", "approved_only": true}),
    );
    assert_eq!(ids_of(&before), vec![text(&first).to_owned()]);

    // The member refines the draft fork in place; his notes.approve is HELD, leaving `first` as
    // the one approved text until the Owner answers yes.
    output(home.call_as(
        &bob,
        &p.place,
        "notes.edit",
        json!({"note": fork, "text": "Sweep, oil, and latch the door at close."}),
    ));
    let bob_approve = home.call_as(&bob, &p.place, "notes.approve", json!({"note": fork}));
    assert_held(&bob_approve, "bob notes.approve on draft fork");
    assert_eq!(
        ids_of(&list_at(
            &home,
            Some(&alice),
            &p.place,
            json!({"kind": "conduct", "approved_only": true}),
        )),
        vec![text(&first).to_owned()],
        "original remains the one approved text while fork ask waits"
    );

    // Owner answers yes on the fork's ask: the fork becomes the ONE approved text (bob as writer,
    // Owner as yes); the old note is archived and cannot be restored alongside it.
    let fork_ask = find_approve_ask(&home.asks_of_at(&home.device, &p.place), &bob);
    output(home.answer_power_ask_as(&home.device, &fork_ask, "ApproveOnce"));
    let approved_fork = wait_for_approved(&home, Some(&alice), &p.place, "conduct", &fork);
    assert_eq!(approved_fork["writer"], bob.id);
    assert_eq!(approved_fork["approved_by"], *home.first_person());

    let after = list_at(
        &home,
        Some(&alice),
        &p.place,
        json!({"kind": "conduct", "approved_only": true}),
    );
    assert_eq!(
        ids_of(&after),
        vec![text(&fork).to_owned()],
        "one note never has two approved texts"
    );
    assert_eq!(after[0]["approved"], json!(true));
    assert_eq!(after[0]["approved_by"], *home.first_person());

    let view_after = home.owner_at(&p.place, "notes.brief.view", json!({"note": fork}));
    assert_eq!(
        view_after["text"],
        json!("Sweep, oil, and latch the door at close.")
    );

    let old_live = home.call_as(
        &home.device,
        &p.place,
        "notes.brief.view",
        json!({"note": first}),
    );
    assert_eq!(word(&old_live), "notes.archived");
    let old_archived = home.owner_at(&p.place, "notes.archived.view", json!({"note": first}));
    assert_eq!(old_archived["text"], json!("Sweep the floor at close."));
    let old_restore = home.call_as(
        &home.device,
        &p.place,
        "notes.restore",
        json!({"note": first}),
    );
    assert_eq!(word(&old_restore), "notes.refused_by_rule");
}

/// Proof (e): archiving and restoring an approved note pass only for an approver at its place;
/// archiving removes it from approved-only lists without erasing it, and restoring brings back the
/// same id and approved text; a member's archive/restore of their own draft passes.
#[test]
fn archive_and_restore_of_an_approved_note_need_the_approver() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let p = home.starts("bakery", "bake bread", &lead, &[&home.root()]);
    home.member_at(&alice, &p.place);

    let rule_text = "Keep the starter fed.";
    let approved_id = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "Starter rule", rule_text, &[]),
    ))["note"]
        .take();
    let draft_id = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "Draft rule", "Try rye flour.", &[]),
    ))["note"]
        .take();
    home.owner_at(&p.place, "notes.approve", json!({"note": approved_id}));

    // Member archives and restores her own draft freely.
    assert_eq!(
        output(home.call_as(&alice, &p.place, "notes.archive", json!({"note": draft_id})))["status"],
        json!("Archived")
    );
    assert_eq!(
        output(home.call_as(&alice, &p.place, "notes.restore", json!({"note": draft_id})))["status"],
        json!("Active")
    );

    // Member cannot archive the approved note.
    let member_archive = home.call_as(
        &alice,
        &p.place,
        "notes.archive",
        json!({"note": approved_id}),
    );
    assert_eq!(word(&member_archive), "notes.approval_required");

    // Owner archives the approved note: gone from approved-only list, text preserved in archive.
    assert_eq!(
        home.owner_at(&p.place, "notes.archive", json!({"note": approved_id}))["status"],
        json!("Archived")
    );
    assert_eq!(
        list_at(
            &home,
            None,
            &p.place,
            json!({"kind": "conduct", "approved_only": true})
        ),
        json!([])
    );
    let archived = home.owner_at(
        &p.place,
        "notes.archived.view",
        json!({"note": approved_id}),
    );
    assert_eq!(archived["text"], json!(rule_text));

    // Member cannot restore the archived approved note.
    let member_restore = home.call_as(
        &alice,
        &p.place,
        "notes.restore",
        json!({"note": approved_id}),
    );
    assert_eq!(word(&member_restore), "notes.approval_required");

    // Owner restores it: back with the same id and approved text.
    assert_eq!(
        home.owner_at(&p.place, "notes.restore", json!({"note": approved_id}))["status"],
        json!("Sealed")
    );
    let back = list_at(
        &home,
        Some(&alice),
        &p.place,
        json!({"kind": "conduct", "approved_only": true}),
    );
    assert_eq!(ids_of(&back), vec![text(&approved_id).to_owned()]);
    assert_eq!(back[0]["approved"], json!(true));
    let view = home.owner_at(&p.place, "notes.brief.view", json!({"note": approved_id}));
    assert_eq!(view["text"], json!(rule_text));
}

/// Proof (f): the approved-only list with places above at a room of P and at a child Project of P
/// hands P's rule (for both Owner and a member of P); at a sibling Project it does not.
#[test]
fn an_approved_rule_holds_in_its_room_and_child_not_its_sibling() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let p = home.starts("harbour", "run the docks", &lead, &[&home.root()]);
    let child = home.starts("lighthouse", "keep the lamp", &lead, &[&p.id]);
    let sibling = home.starts("quarry", "cut stone", &lead, &[&home.root()]);
    home.member_at(&alice, &p.place);
    home.member_at(&alice, &sibling.place);

    let room_place = with(
        &p.place,
        json!({"relationship": {"One": Id::of(Purpose::new("test.conduct.room"), &[b"boathouse"])}}),
    );
    let room = home.room_at(&room_place, &[&alice]);

    let rule_p = home.owner_at(
        &p.place,
        "notes.create",
        note(
            "conduct",
            "Harbour rule",
            "Check the moorings at dusk.",
            &[],
        ),
    )["note"]
        .take();
    home.owner_at(&p.place, "notes.approve", json!({"note": rule_p}));
    // An unapproved draft at P must not appear in approved-only lists.
    home.owner_at(
        &p.place,
        "notes.create",
        note("conduct", "Draft rule", "Unapproved idea.", &[]),
    );

    let query = json!({
        "kind": "conduct",
        "approved_only": true,
        "include_above": true,
    });
    for caller in [None, Some(&alice)] {
        let in_room = list_at(&home, caller, &room.place, query.clone());
        assert_eq!(
            ids_of(&in_room),
            vec![text(&rule_p).to_owned()],
            "P's approved rule holds in its room"
        );
        assert_eq!(in_room[0]["place"], p.place);

        let in_child = list_at(&home, caller, &child.place, query.clone());
        assert_eq!(
            ids_of(&in_child),
            vec![text(&rule_p).to_owned()],
            "P's approved rule holds in its child Project"
        );
        assert_eq!(in_child[0]["place"], p.place);

        let in_sibling = list_at(&home, caller, &sibling.place, query.clone());
        assert_eq!(
            in_sibling,
            json!([]),
            "P's approved rule does not hold in a sibling Project"
        );
    }
}

/// Proof (f), added (Design 06:58): a conduct note approved at the vault's top holds two levels
/// down and in that Project's room; a Project with two parents is handed the rules of both (and
/// their shared ancestors) each once; a narrower approver cannot switch off a wider rule; Owner's
/// archive at the top takes it out of every such list and restore brings it back.
#[test]
fn a_vault_top_rule_and_two_parent_rules_hold_once_down_the_graph_and_archive_at_the_top() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let child_approver = home.person("child_approver");
    // Vault-wide member in home.place's world.
    home.member(&alice);

    let grand = home.starts("guild", "coordinate craft", &lead, &[&home.root()]);
    let parent_a = home.starts("woodshop", "work timber", &lead, &[&grand.id]);
    let parent_b = home.starts("smithy", "work iron", &lead, &[&grand.id]);
    let child = home.starts(
        "wheelwright",
        "build wheels",
        &lead,
        &[&parent_a.id, &parent_b.id],
    );
    home.member_at(&child_approver, &child.place);
    home.give_at(
        &child.place,
        child_approver.holder(),
        &["notes.approve"],
        json!("Ordinary"),
    );

    let child_room_place = with(
        &child.place,
        json!({"relationship": {"One": Id::of(Purpose::new("test.conduct.room"), &[b"spoke-bench"])}}),
    );
    let child_room = home.room_at(&child_room_place, &[&alice]);

    let approve_rule = |place: &Value, title: &str, body: &str| -> Value {
        let id =
            home.owner_at(place, "notes.create", note("conduct", title, body, &[]))["note"].take();
        home.owner_at(place, "notes.approve", json!({"note": id}));
        id
    };

    let top_text = "Sign the log before lighting a hearth.";
    let top_rule = approve_rule(&home.place, "Vault-wide rule", top_text);
    let grand_rule = approve_rule(&grand.place, "Guild rule", "Keep aisles clear.");
    let rule_a = approve_rule(&parent_a.place, "Woodshop rule", "Sweep sawdust daily.");
    let rule_b = approve_rule(&parent_b.place, "Smithy rule", "Quench hot tongs.");
    let child_rule = approve_rule(&child.place, "Wheelwright rule", "True every rim.");

    let query = json!({
        "kind": "conduct",
        "approved_only": true,
        "include_above": true,
    });
    let expected_all: BTreeSet<String> = [&top_rule, &grand_rule, &rule_a, &rule_b, &child_rule]
        .into_iter()
        .map(|id| text(id).to_owned())
        .collect();

    for caller in [None, Some(&alice)] {
        for place in [&child.place, &child_room.place] {
            let ids = ids_of(&list_at(&home, caller, place, query.clone()));
            assert_eq!(
                ids.len(),
                expected_all.len(),
                "each rule (including top and diamond grandparent) must be handed once: {ids:?}"
            );
            let set: BTreeSet<String> = ids.into_iter().collect();
            assert_eq!(set, expected_all);
        }
    }

    // A narrower approver at `child` cannot archive or switch off a wider rule.
    let child_archive_top = home.call_as(
        &child_approver,
        &child.place,
        "notes.archive",
        json!({"note": top_rule}),
    );
    assert_eq!(word(&child_archive_top), "notes.no_such_note");
    let top_archive_by_child = home.call_as(
        &child_approver,
        &home.place,
        "notes.archive",
        json!({"note": top_rule}),
    );
    assert!(
        top_archive_by_child["error"].is_object(),
        "child-only approver cannot archive a vault-top rule: {top_archive_by_child}"
    );

    // Owner archives the top rule where it stands: gone from every place below.
    home.owner_at(&home.place, "notes.archive", json!({"note": top_rule}));
    let expected_without_top: BTreeSet<String> = [&grand_rule, &rule_a, &rule_b, &child_rule]
        .into_iter()
        .map(|id| text(id).to_owned())
        .collect();
    for place in [
        &parent_a.place,
        &parent_b.place,
        &child.place,
        &child_room.place,
    ] {
        let ids = ids_of(&list_at(&home, None, place, query.clone()));
        assert!(
            !ids.contains(&text(&top_rule).to_owned()),
            "archived top rule must not appear at {place}: {ids:?}"
        );
    }
    let child_without_top: BTreeSet<String> =
        ids_of(&list_at(&home, Some(&alice), &child.place, query.clone()))
            .into_iter()
            .collect();
    assert_eq!(child_without_top, expected_without_top);

    // Owner restores the top rule at the top: back everywhere with the same id and text.
    home.owner_at(&home.place, "notes.restore", json!({"note": top_rule}));
    for place in [&child.place, &child_room.place] {
        let ids: BTreeSet<String> = ids_of(&list_at(&home, Some(&alice), place, query.clone()))
            .into_iter()
            .collect();
        assert_eq!(ids, expected_all);
    }
    let top_view = home.owner_at(&home.place, "notes.brief.view", json!({"note": top_rule}));
    assert_eq!(top_view["text"], json!(top_text));

    // Also verify the vault's root Project world: a conduct note approved at `root.place` holds
    // two levels down (`root -> r_parent -> r_child`) and in `r_child`'s room, and archives/restores there.
    let root = home.root_project();
    let r_parent = home.starts_in(&root.place, "root-parent", "top branch", &lead, &[&root.id]);
    let r_child = home.starts_in(
        &root.place,
        "root-child",
        "sub branch",
        &lead,
        &[&r_parent.id],
    );
    let r_room_place = with(
        &r_child.place,
        json!({"relationship": {"One": Id::of(Purpose::new("test.conduct.room"), &[b"root-room"])}}),
    );
    let r_room = home.room_at(&r_room_place, &[&lead]);
    let root_rule = approve_rule(&root.place, "Root rule", "Respect the charter.");
    for place in [&r_child.place, &r_room.place] {
        assert_eq!(
            ids_of(&list_at(&home, None, place, query.clone())),
            vec![text(&root_rule).to_owned()]
        );
    }
    home.owner_at(&root.place, "notes.archive", json!({"note": root_rule}));
    for place in [&r_child.place, &r_room.place] {
        assert_eq!(list_at(&home, None, place, query.clone()), json!([]));
    }
    home.owner_at(&root.place, "notes.restore", json!({"note": root_rule}));
    for place in [&r_child.place, &r_room.place] {
        assert_eq!(
            ids_of(&list_at(&home, None, place, query.clone())),
            vec![text(&root_rule).to_owned()]
        );
    }
}

/// Proof (h): setting `notes.kind.seal` to `granted` on another kind gives that kind the same
/// granted-seal behaviour; setting it back to `writer` on `conduct` lets any caller of
/// `notes.seal` seal `conduct` notes.
#[test]
fn the_seal_key_on_another_kind_and_back() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let p = home.starts("foundry", "cast bronze", &lead, &[&home.root()]);
    home.member_at(&alice, &p.place);

    // 1. Set `observation` to `granted`.
    set_kind_seal(
        &home,
        &p.place,
        json!({
            "kind": "observation",
            "name": "observation",
            "extraction": "allowed",
            "level": "relationship",
            "retention": "durable",
            "archive_after_days": null,
        }),
        "granted",
    );
    let kinds = home.owner_at(&p.place, "notes.kind.list", json!({}));
    assert_eq!(find_kind(&kinds, "observation")["seal"], json!("granted"));

    let obs = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("observation", "Furnace check", "Crucible is sound.", &[]),
    ))["note"]
        .take();
    let sealed = home.call_as(&alice, &p.place, "notes.seal", json!({"note": obs}));
    assert_eq!(word(&sealed), "notes.approval_required");
    assert!(why(&sealed).contains("notes.approve"));
    let held_approve = home.call_as(&alice, &p.place, "notes.approve", json!({"note": obs}));
    assert_held(&held_approve, "alice notes.approve on granted observation");
    let obs_ask = find_approve_ask(&home.asks_of_at(&home.device, &p.place), &alice);
    output(home.answer_power_ask_as(&home.device, &obs_ask, "ApproveOnce"));
    let approved_obs = wait_for_approved(&home, Some(&alice), &p.place, "observation", &obs);
    assert_eq!(approved_obs["writer"], alice.id);
    assert_eq!(approved_obs["approved_by"], *home.first_person());

    let denied_archive = home.call_as(&alice, &p.place, "notes.archive", json!({"note": obs}));
    assert_eq!(word(&denied_archive), "notes.approval_required");
    home.owner_at(&p.place, "notes.archive", json!({"note": obs}));

    // 2. Set `conduct` back to `writer`: any caller of `notes.seal` seals it.
    set_kind_seal(
        &home,
        &p.place,
        json!({
            "kind": "conduct",
            "name": "conduct",
            "extraction": "after_seal",
            "level": "vault",
            "retention": "durable",
            "archive_after_days": null,
        }),
        "writer",
    );
    let kinds = home.owner_at(&p.place, "notes.kind.list", json!({}));
    assert_eq!(find_kind(&kinds, "conduct")["seal"], json!("writer"));
    assert_eq!(find_kind(&kinds, "observation")["seal"], json!("granted"));

    let conduct_note = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("conduct", "Open rule", "Wear gloves near the pour.", &[]),
    ))["note"]
        .take();
    let sealed_now = output(home.call_as(
        &alice,
        &p.place,
        "notes.seal",
        json!({"note": conduct_note}),
    ));
    assert_eq!(sealed_now["status"], json!("Sealed"));
}

fn observation_register_args() -> Value {
    json!({
        "kind": "observation",
        "name": "observation",
        "extraction": "allowed",
        "level": "relationship",
        "retention": "durable",
        "archive_after_days": null,
    })
}

fn conduct_register_args() -> Value {
    json!({
        "kind": "conduct",
        "name": "conduct",
        "extraction": "after_seal",
        "level": "vault",
        "retention": "durable",
        "archive_after_days": null,
    })
}

fn set_kind_row_setting(home: &Projects, place: &Value, row: &Value, key: &str, value: Value) {
    home.owner_at(
        place,
        "setting.set_at_row",
        json!({
            "at": {
                "key": key,
                "kind": "notes.kind",
                "row": row,
                "person": null,
            },
            "value": value,
        }),
    );
}

/// Fix-hold L1: a Project admin (holding `roles::ADMIN`, without `setting.set_at_row` or
/// `notes.approve`) cannot strip Owner `notes.kind.*` row Settings on shipped kinds (`observation`,
/// `conduct`) by calling `notes.kind.archive` on their registration rows.
#[test]
fn admin_cannot_strip_shipped_kind_settings_by_archiving_its_row() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let p = home.starts("foundry", "cast bronze", &lead, &[&home.root()]);
    home.member_at(&alice, &p.place);
    home.owner(
        "grant.give_role",
        json!({"holder": lead.holder(), "role": "admin", "reach": {"At": p.place}}),
    );

    // Owner configures `observation` (seal = granted, level = vault, archive_after = 30)
    // and `conduct` (seal = writer) at P.
    set_kind_seal(&home, &p.place, observation_register_args(), "granted");
    let kinds_before = home.owner_at(&p.place, "notes.kind.list", json!({}));
    let obs_key = find_kind(&kinds_before, "observation")["key"].clone();
    assert!(!obs_key.is_null());
    set_kind_row_setting(
        &home,
        &p.place,
        &obs_key,
        "notes.kind.level",
        json!({"Text": "vault"}),
    );
    set_kind_row_setting(
        &home,
        &p.place,
        &obs_key,
        "notes.kind.archive_after",
        json!({"Int": 30}),
    );

    set_kind_seal(&home, &p.place, conduct_register_args(), "writer");
    let kinds_before = home.owner_at(&p.place, "notes.kind.list", json!({}));
    let conduct_key = find_kind(&kinds_before, "conduct")["key"].clone();
    assert!(!conduct_key.is_null());

    // Project admin without `setting.set_at_row` or `notes.approve` cannot archive shipped kinds.
    let archive_obs = home.call_as(
        &lead,
        &p.place,
        "notes.kind.archive",
        json!({"kind": "observation"}),
    );
    assert_eq!(word(&archive_obs), "notes.refused_by_rule");

    let archive_conduct = home.call_as(
        &lead,
        &p.place,
        "notes.kind.archive",
        json!({"kind": "conduct"}),
    );
    assert_eq!(word(&archive_conduct), "notes.refused_by_rule");

    // Row Settings and keys remain intact for both shipped kinds.
    let kinds_after = home.owner_at(&p.place, "notes.kind.list", json!({}));
    let obs = find_kind(&kinds_after, "observation");
    assert_eq!(obs["seal"], json!("granted"));
    assert_eq!(obs["level"], json!("vault"));
    assert_eq!(obs["retention"], json!("archive_after_days"));
    assert_eq!(obs["archive_after_days"], json!(30));
    assert_eq!(obs["key"], obs_key);

    let conduct = find_kind(&kinds_after, "conduct");
    assert_eq!(conduct["seal"], json!("writer"));
    assert_eq!(conduct["key"], conduct_key);

    // A member calling `notes.seal` on an `observation` note is still refused
    // `notes.approval_required`.
    let obs_note = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("observation", "Temp log", "Crucible at 1100C.", &[]),
    ))["note"]
        .take();
    let sealed = home.call_as(&alice, &p.place, "notes.seal", json!({"note": obs_note}));
    assert_eq!(word(&sealed), "notes.approval_required");
}

/// Fix-hold L3: a Project admin registering a shipped kind at project P (without
/// `setting.set_at_row`) cannot shadow the Owner's world-level `notes.kind.*` row Settings; an
/// explicit Owner override at P's own row still takes effect at P.
#[test]
fn admin_registering_shipped_kind_at_project_cannot_shadow_world_settings() {
    let home = Projects::with(&[]);
    let lead = home.person("lead");
    let alice = home.person("alice");
    let p = home.starts("foundry", "cast bronze", &lead, &[&home.root()]);
    // World-wide member so alice's view includes the world-level kind registration row.
    home.member(&alice);
    home.owner(
        "grant.give_role",
        json!({"holder": lead.holder(), "role": "admin", "reach": {"At": p.place}}),
    );

    // Owner registers `observation` at the world (outside projects) and sets `seal = granted`
    // (plus `archive_after = 30`) on that world row.
    set_kind_seal(&home, &home.place, observation_register_args(), "granted");
    let world_kinds = home.owner_at(&home.place, "notes.kind.list", json!({}));
    let world_obs_key = find_kind(&world_kinds, "observation")["key"].clone();
    assert!(!world_obs_key.is_null());
    set_kind_row_setting(
        &home,
        &home.place,
        &world_obs_key,
        "notes.kind.archive_after",
        json!({"Int": 30}),
    );

    // Project admin at P calls `notes.kind.register` for `observation` at P, creating a fresh
    // project-local row with no row Settings.
    output(home.call_as(
        &lead,
        &p.place,
        "notes.kind.register",
        observation_register_args(),
    ));

    // At P, `observation` still inherits `seal == "granted"` and `archive_after_days == 30`.
    let owner_p_kinds = home.owner_at(&p.place, "notes.kind.list", json!({}));
    let owner_obs = find_kind(&owner_p_kinds, "observation");
    let p_obs_key = owner_obs["key"].clone();
    assert!(!p_obs_key.is_null());
    assert_ne!(p_obs_key, world_obs_key);
    assert_eq!(owner_obs["seal"], json!("granted"));
    assert_eq!(owner_obs["archive_after_days"], json!(30));

    let alice_p_kinds = output(home.call_as(&alice, &p.place, "notes.kind.list", json!({})));
    assert_eq!(
        find_kind(&alice_p_kinds, "observation")["seal"],
        json!("granted")
    );

    let obs_note = output(home.call_as(
        &alice,
        &p.place,
        "notes.create",
        note("observation", "Pour note", "Mould pre-heated.", &[]),
    ))["note"]
        .take();
    let denied = home.call_as(&alice, &p.place, "notes.seal", json!({"note": obs_note}));
    assert_eq!(word(&denied), "notes.approval_required");

    // Owner explicitly sets `notes.kind.seal = writer` at P's `observation` row: P overrides the
    // world row for `seal` while unset keys (`archive_after_days`) stay inherited from the world.
    set_kind_row_setting(
        &home,
        &p.place,
        &p_obs_key,
        "notes.kind.seal",
        json!({"Text": "writer"}),
    );

    let p_kinds_after = home.owner_at(&p.place, "notes.kind.list", json!({}));
    let p_obs_after = find_kind(&p_kinds_after, "observation");
    assert_eq!(p_obs_after["seal"], json!("writer"));
    assert_eq!(p_obs_after["archive_after_days"], json!(30));

    // The world itself still keeps `seal == "granted"`.
    let world_kinds_after = home.owner_at(&home.place, "notes.kind.list", json!({}));
    assert_eq!(
        find_kind(&world_kinds_after, "observation")["seal"],
        json!("granted")
    );

    // Member can now `notes.seal` the `observation` note at P.
    let sealed = output(home.call_as(&alice, &p.place, "notes.seal", json!({"note": obs_note})));
    assert_eq!(sealed["status"], json!("Sealed"));
}
