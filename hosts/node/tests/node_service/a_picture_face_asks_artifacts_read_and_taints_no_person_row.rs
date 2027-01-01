use core_base::fingerprint::{Id, Purpose};
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::people as people_verbs;
use core_grant::{GrantKind, GrantState, Reach};
use core_pack::{PackState, grant_counts, read_row};
use core_pack_api::decls::grant::{pack_holder, powers};
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Version};
use core_people::person::{Face, SET_OWN_FACE, SetFaceArgs};
use pack_artifacts::{forms::Uploaded, verbs as files};
use proofs_host::calling_pack::{self, Called};
use proofs_host::kit::artifact;
use proofs_host::program::{Home, Seat, note, output, read, text, with, word};
use proofs_host::{Build, Vault, decode, done};
use serde_json::{Value, json};

use super::{face_of, fields, members, portrait, read_file, upload, visible};

fn held(home: &Home, seat: &Seat, title: &str, bytes: &[u8]) -> Value {
    let overrides = json!({
        "extraction": "disabled",
        "level": "writer_only",
        "retention": null,
        "archive_after_days": null,
    });
    let created = home.by(
        seat,
        "notes.create",
        with(
            &note("diary", title, "private note backing held avatar", &[]),
            json!({"overrides": overrides, "source": "UserStated"}),
        ),
    );
    let made_from = json!({
        "artifact": artifact(&created["note"]),
        "version": 1,
    });

    let args = upload(&format!("{title}.png"), bytes, made_from);
    portrait(home.by(seat, "artifacts.upload", args))
}

fn set(home: &Home, seat: &Seat, picture: &Value) -> Value {
    home.tell_as(
        seat,
        json!({"verb": "people.set_own_face", "args": {"face": picture}}),
    )
}

#[test]
fn a_caller_with_sight_but_no_artifacts_read_neither_sets_nor_probes_a_picture_face() {
    let home = Home::with(&["artifacts"]);
    home.never_ask();
    let alice = home.person("Alice");
    let bob = home.person("Bob");
    let scout = home.seat("Scout");
    home.member(&alice);
    home.give(bob.holder(), &["memory.read", "people.read"]);
    home.member(&scout);

    let bytes = b"\x89PNG\r\n\x1a\nsecret picture face bytes";
    let picture = portrait(home.by(
        &alice,
        "artifacts.upload",
        upload("alice.png", bytes, Value::Null),
    ));
    let missing_id = Id::of(Purpose::new("test.missing_face"), &[b"missing"]);
    let missing = json!({"file": missing_id, "version": 1});
    let withheld = |seat: &Seat| {
        let actual = set(&home, seat, &picture);
        let absent = set(&home, seat, &missing);
        assert_eq!(word(&actual), "memory.no_such_row");
        assert_eq!(word(&actual), word(&absent));
        assert_eq!(
            text(&actual["error"]["data"]["why"]),
            text(&absent["error"]["data"]["why"])
        );
        assert_eq!(actual["error"]["message"], absent["error"]["message"]);
    };
    withheld(&bob);
    home.set(
        "grant.agent_access_pauses_after_unused_ms",
        json!({"Int": 0}),
    );
    let paused = home.call_as(&scout, &home.place, "artifacts.read", read_file(&picture));
    assert_eq!(word(&paused), "grant.paused", "{paused}");
    withheld(&scout);

    let who = home.by(&alice, "people.read", Value::Null);
    assert!(face_of(&who, &bob.id).is_none());
    assert!(face_of(&who, &scout.id).is_none());
}

#[test]
fn a_face_set_to_a_held_file_leaves_the_persons_name_and_aliases_to_every_member() {
    let (home, alice, bob) = members(&["artifacts", "notes"]);
    home.set(
        "artifacts.kind.fillers",
        json!({
            "Map": {
                "artifacts.file": { "Name": "artifacts" },
                "notes.note": { "Name": "notes" },
                "notes.private_note": { "Name": "notes" },
            }
        }),
    );

    let owner = home.owner_key("owner-face-held");
    let change = |seat: &Seat, verb: &str, args: Value| {
        output(home.tell_as(seat, json!({"verb": verb, "args": args})));
    };
    let alias = |seat: &Seat, name: &str| {
        change(
            seat,
            "people.edit_aliases",
            json!({"person": seat.id, "add": [name], "remove": []}),
        );
    };
    let rename = |seat: &Seat, label: &str| {
        change(
            seat,
            "people.rename",
            json!({"person": seat.id, "label": label}),
        );
    };
    let roster = |viewer: &Seat| home.by(viewer, "people.read", Value::Null);
    let check = |who: &Value, seat: &Seat, name: &str, expected: &[&str]| {
        assert_eq!(fields(who, "labels", &seat.id).next(), Some(&json!(name)));
        let mut aliases: Vec<_> = fields(who, "aliases", &seat.id).map(text).collect();
        aliases.sort_unstable();
        assert_eq!(aliases, expected);
    };

    alias(&alice, "Ally");
    alias(&bob, "Bobby");
    let picture = held(
        &home,
        &alice,
        "alice-held-avatar",
        b"\x89PNG\r\n\x1a\nalice held portrait",
    );
    let direct = home.call_as(&bob, &home.place, "artifacts.read", read_file(&picture));
    assert_eq!(word(&direct), "artifacts.no_such_artifact", "{direct}");
    output(set(&home, &alice, &picture));
    let who = roster(&bob);
    check(&who, &alice, "Alice", &["Ally"]);
    assert!(face_of(&who, &alice.id).is_none());
    visible(&home, &roster(&alice), &alice.id, &picture);

    rename(&alice, "Alice Renamed");
    let who = roster(&bob);
    check(&who, &alice, "Alice Renamed", &["Alice", "Ally"]);
    assert!(face_of(&who, &alice.id).is_none());

    let picture = held(
        &home,
        &owner,
        "owner-held-avatar",
        b"\x89PNG\r\n\x1a\nowner held portrait",
    );
    change(
        &owner,
        "people.set_own_face",
        json!({"person": bob.id, "face": picture}),
    );
    let who = roster(&bob);
    check(&who, &bob, "Bob", &["Bobby"]);
    assert!(face_of(&who, &bob.id).is_none());
    rename(&bob, "Bob Still Free");
    alias(&bob, "Rob");
    output(set(&home, &bob, &json!(7)));
    let who = roster(&alice);
    check(&who, &bob, "Bob Still Free", &["Bob", "Bobby", "Rob"]);
    assert_eq!(face_of(&who, &bob.id), Some(&json!(7)));
}

#[test]
fn one_who_may_read_the_file_still_sets_it_as_a_face() {
    let (home, alice, bob) = members(&["artifacts"]);
    let bytes = b"\x89PNG\r\n\x1a\nreadable face portrait bytes";
    let picture = portrait(home.by(
        &alice,
        "artifacts.upload",
        upload("readable.png", bytes, Value::Null),
    ));
    output(set(&home, &alice, &picture));
    let who = home.by(&bob, "people.read", Value::Null);
    let face = visible(&home, &who, &alice.id, &picture);
    let file = home.by(&bob, "artifacts.read", read_file(face));
    assert_eq!(read::<Vec<u8>>(&file["bytes"]), bytes);
}

#[test]
fn a_pack_whose_hash_holds_no_live_artifacts_read_is_shown_no_picture_face() {
    let home_place = Place::whole_world(Id::of(Purpose::new("test.world"), &[b"home"]));
    let artifacts = pack_artifacts::declaration();
    let (caller_v1, caller_body_v1) = calling_pack::calling_any([powers::READ, people_verbs::READ]);

    let build_v1 = Build::default()
        .with_pack(artifacts.clone(), pack_artifacts::body())
        .with_pack(caller_v1.clone(), caller_body_v1);
    let mut vault = Vault::open(build_v1);
    vault.never_ask_for_reversible_work();
    vault.install(&artifacts);
    vault.install(&caller_v1);

    let owner_id = vault.owner_person();

    let asked: pack_artifacts::forms::Upload = read(&upload(
        "avatar.png",
        b"\x89PNG\r\n\x1a\ncard-t13-face",
        Value::Null,
    ));
    let kept: Uploaded = vault.owner(files::UPLOAD, &asked, home_place);
    assert_eq!(kept.version, 1);
    let file_id = kept.file;
    let _: () = vault.owner(
        SET_OWN_FACE,
        &SetFaceArgs {
            person: None,
            face: Some(Face::File {
                file: file_id,
                version: 1,
            }),
        },
        home_place,
    );

    let build_v2 = vault.build.linked_before(|d| {
        if d.name == calling_pack::PACK {
            d.version = Version::new(0, 2, 0);
        }
    });
    let caller_v2 = build_v2
        .compiled
        .iter()
        .find(|d| d.name == calling_pack::PACK)
        .cloned()
        .expect("caller v2 declaration");
    vault.build = build_v2;
    vault.reopen();
    vault.accept_upgrade(&caller_v2);
    vault.tick_after(100);

    let read_via_caller = |vault: &mut Vault| -> people_verbs::WhoIsInForm {
        let frame = ActInput {
            args: calling_pack::args_for(&people_verbs::READ, &ActInput::default()),
            ..ActInput::default()
        };
        let ans = vault.owner_frame(calling_pack::CALL, frame, home_place);
        let called: Called = decode(&done(ans, &calling_pack::CALL).0);
        let raw = called
            .done
            .unwrap_or_else(|| panic!("caller's people.read refused: {:?}", called.refused));
        decode(&raw)
    };

    let before = read_via_caller(&mut vault);
    assert!(before.labels.iter().any(|(p, _)| *p == owner_id));
    assert!(!before.faces.iter().any(|(p, _)| *p == owner_id));

    let old_install_grant = vault.give_of_kind(
        pack_holder(&calling_pack::PACK),
        None,
        &[files::READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let seen_live = read_via_caller(&mut vault);
    assert!(
        seen_live.faces.contains(&(
            owner_id,
            people_verbs::FaceSeen::File {
                file: file_id,
                version: 1,
                place: home_place,
            },
        )),
        "pack with live artifacts.read should see Owner's picture face: {:?}",
        seen_live.faces,
    );

    // A standing installation Grant for v1 is inert under v2's active hash (Card T13).
    vault.bind_grant_to_hash(
        &calling_pack::PACK,
        caller_v1.content_hash(),
        old_install_grant,
    );
    let (_, cat_row) = read_row(&vault.host().gate().store_snapshot(), &calling_pack::PACK)
        .expect("catalogue reads")
        .expect("caller catalogue row");
    assert_eq!(cat_row.state, PackState::Active);
    assert_eq!(cat_row.pin_in_force(), Some(caller_v2.pin()));
    assert!(
        !grant_counts(&cat_row, old_install_grant.0),
        "v1 install Grant must be inert under v2's content hash"
    );
    let shown_after: grant_verbs::Shown =
        vault.owner(grant_verbs::SHOW, &(), core_vault::log::log_place());
    assert!(
        shown_after
            .grants
            .iter()
            .any(|(g, state)| g.id == old_install_grant && *state == GrantState::Standing),
        "v1 install Grant must still be standing in Grant's fold to exercise Card T13"
    );

    let seen_inert = read_via_caller(&mut vault);
    assert!(
        seen_inert.labels.iter().any(|(p, _)| *p == owner_id),
        "v2 still reads the roster"
    );
    assert!(
        !seen_inert.faces.iter().any(|(p, _)| *p == owner_id),
        "pack with only an inert artifacts.read Grant must be shown no picture face: {:?}",
        seen_inert.faces,
    );
}
