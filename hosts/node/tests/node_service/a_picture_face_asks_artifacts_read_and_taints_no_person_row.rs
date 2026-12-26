//! A picture face asks live `artifacts.read` by the judge's one rule on both read and write,
//! never acts as an existence oracle on `artifacts.version`, and pins without serving held
//! artifact rows into the act's core view so a person's row stays readable to every member.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::people as people_verbs;
use core_grant::{GrantKind, GrantState, Reach};
use core_pack::{KIND_CATALOGUE, PackState, grant_came_with, grant_counts, read_row, row_key};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{pack_holder, powers};
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{
    Batch, BlobHash, Change, Draft, Expected, KindDecl, ReaderRule, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FileKindDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::person::{Face, SET_OWN_FACE, SetFaceArgs};
use proofs_host::calling_pack::{self, Called};
use proofs_host::kit::artifact;
use proofs_host::program::{Home, Seat, note, output, read, shown, with, word};
use proofs_host::{Build, Vault, decode, done};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn face_of<'a>(who: &'a Value, person: &Value) -> Option<&'a Value> {
    who["faces"]
        .as_array()
        .expect("faces array")
        .iter()
        .find(|pair| &pair[0] == person)
        .map(|pair| &pair[1])
}

fn label_of<'a>(who: &'a Value, person: &Value) -> Option<&'a str> {
    who["labels"]
        .as_array()
        .expect("labels array")
        .iter()
        .find(|pair| &pair[0] == person)
        .and_then(|pair| pair[1].as_str())
}

fn aliases_of(who: &Value, person: &Value) -> Vec<String> {
    who["aliases"]
        .as_array()
        .expect("aliases array")
        .iter()
        .filter(|pair| &pair[0] == person)
        .map(|pair| pair[1].as_str().expect("alias string").to_string())
        .collect()
}

fn refusal_word_and_text(answer: &Value) -> (&str, &str, Option<&str>) {
    let w = word(answer);
    let why = answer["error"]["data"]["why"]
        .as_str()
        .unwrap_or_else(|| panic!("refusal why text: {answer}"));
    let message = answer["error"]["message"].as_str();
    (w, why, message)
}

fn upload_file(
    home: &Home,
    seat: &Seat,
    name: &str,
    bytes: &[u8],
    made_from: Value,
) -> (Value, u64) {
    let uploaded = home.by(
        seat,
        "artifacts.upload",
        json!({
            "file": null,
            "name": name,
            "media_type": "image/png",
            "bytes": bytes,
            "fork_from": null,
            "made_from": made_from,
        }),
    );
    let file = uploaded["file"].clone();
    let version = uploaded["version"].as_u64().expect("version number");
    (file, version)
}

fn create_held_note_file(home: &Home, seat: &Seat, title: &str, bytes: &[u8]) -> (Value, u64) {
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
    upload_file(home, seat, &format!("{title}.png"), bytes, made_from)
}

#[test]
fn a_caller_with_sight_but_no_artifacts_read_neither_sets_nor_probes_a_picture_face() {
    let home = Home::with(&["artifacts"]);
    home.never_ask();

    let alice = home.person("Alice");
    let bob = home.person("Bob");
    let scout = home.seat("Scout");
    home.member(&alice);
    // Bob has Scope sight at home.place (via memory.read) and people.read, but NO artifacts.read.
    home.give(bob.holder(), &["memory.read", "people.read"]);
    // Scout is an agent with full member access (including sight and artifacts.read) that we pause.
    home.member(&scout);

    let picture = b"\x89PNG\r\n\x1a\nsecret picture face bytes";
    let (file, version) = upload_file(&home, &alice, "alice.png", picture, Value::Null);
    let missing_file = json!(Id::of(Purpose::new("test.missing_face"), &[b"missing"]));

    // 1. Bob (sight at the file's place, no artifacts.read) cannot set the face and gets the exact
    //    same refusal word and text for the existing version as for a missing version.
    let existing_bob = home.tell_as(
        &bob,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": { "file": file, "version": version } },
        }),
    );
    let missing_bob = home.tell_as(
        &bob,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": { "file": missing_file, "version": 1 } },
        }),
    );
    assert_eq!(
        refusal_word_and_text(&existing_bob),
        refusal_word_and_text(&missing_bob),
        "existing ({}) vs missing ({}) must not form an oracle",
        shown(&existing_bob),
        shown(&missing_bob),
    );
    assert_eq!(word(&existing_bob), "memory.no_such_row");

    // 2. Scout's agent Grant is paused via grant.agent_access_pauses_after_unused_ms = 0:
    //    artifacts.read is paused, so setting an existing version is refused identically to a
    //    missing version (word and text).
    home.set(
        "grant.agent_access_pauses_after_unused_ms",
        json!({"Int": 0}),
    );
    let paused_read = home.call_as(
        &scout,
        &home.place,
        "artifacts.read",
        json!({
            "artifact": artifact(&file),
            "version": version,
            "from": 0,
            "len": null,
        }),
    );
    assert_eq!(
        word(&paused_read),
        "grant.paused",
        "scout's artifacts.read must be paused: {}",
        shown(&paused_read),
    );

    let existing_scout = home.tell_as(
        &scout,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": { "file": file, "version": version } },
        }),
    );
    let missing_scout = home.tell_as(
        &scout,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": { "file": missing_file, "version": 1 } },
        }),
    );
    assert_eq!(
        refusal_word_and_text(&existing_scout),
        refusal_word_and_text(&missing_scout),
        "paused existing ({}) vs missing ({}) must not form an oracle",
        shown(&existing_scout),
        shown(&missing_scout),
    );
    assert_eq!(word(&existing_scout), "memory.no_such_row");

    // Neither Bob nor Scout got a picture face set.
    let who = home.by(&alice, "people.read", Value::Null);
    assert!(face_of(&who, &bob.id).is_none());
    assert!(face_of(&who, &scout.id).is_none());
}

#[test]
fn a_face_set_to_a_held_file_leaves_the_persons_name_and_aliases_to_every_member() {
    let home = Home::with(&["artifacts", "notes"]);
    home.never_ask();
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

    let alice = home.person("Alice");
    let bob = home.person("Bob");
    let owner = home.owner_key("owner-face-held");
    home.member(&alice);
    home.member(&bob);

    // Give Alice and Bob explicit aliases before any picture face is set.
    output(home.tell_as(
        &alice,
        json!({
            "verb": "people.edit_aliases",
            "args": { "person": alice.id, "add": ["Ally"], "remove": [] },
        }),
    ));
    output(home.tell_as(
        &bob,
        json!({
            "verb": "people.edit_aliases",
            "args": { "person": bob.id, "add": ["Bobby"], "remove": [] },
        }),
    ));

    // Alice creates a held file (derived from her writer-only private note -> readers = {Alice}).
    let (held_file, held_version) = create_held_note_file(
        &home,
        &alice,
        "alice-held-avatar",
        b"\x89PNG\r\n\x1a\nalice held portrait",
    );

    // Confirm Bob cannot read the held file directly.
    let bob_direct = home.call_as(
        &bob,
        &home.place,
        "artifacts.read",
        json!({
            "artifact": artifact(&held_file),
            "version": held_version,
            "from": 0,
            "len": null,
        }),
    );
    assert_eq!(
        word(&bob_direct),
        "artifacts.no_such_artifact",
        "held file must be withheld from Bob: {}",
        shown(&bob_direct),
    );

    // Alice sets her own face to her held file: must succeed without tainting Alice's person row.
    let set_alice = home.tell_as(
        &alice,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": { "file": held_file, "version": held_version } },
        }),
    );
    assert_eq!(
        set_alice["result"]["answer"],
        "done",
        "setting face to a held file must succeed: {}",
        shown(&set_alice),
    );

    // Bob (outside the held file's readers) still reads Alice's name and aliases; only her face
    // is omitted. Alice still reads her own picture face.
    let bob_who = home.by(&bob, "people.read", Value::Null);
    assert_eq!(label_of(&bob_who, &alice.id), Some("Alice"));
    assert_eq!(aliases_of(&bob_who, &alice.id), vec!["Ally"]);
    assert!(
        face_of(&bob_who, &alice.id).is_none(),
        "withheld held face file must be omitted for Bob"
    );

    let alice_who = home.by(&alice, "people.read", Value::Null);
    let alice_face = face_of(&alice_who, &alice.id).expect("Alice sees her own held face");
    assert_eq!(alice_face["file"], held_file);
    assert_eq!(alice_face["version"], held_version);

    // After a later rename of Alice, Bob still reads Alice's new name and former aliases, with
    // only her face omitted.
    output(home.tell_as(
        &alice,
        json!({
            "verb": "people.rename",
            "args": { "person": alice.id, "label": "Alice Renamed" },
        }),
    ));
    let bob_after_rename = home.by(&bob, "people.read", Value::Null);
    assert_eq!(
        label_of(&bob_after_rename, &alice.id),
        Some("Alice Renamed")
    );
    let bob_seen_aliases = aliases_of(&bob_after_rename, &alice.id);
    assert!(
        bob_seen_aliases.contains(&"Alice".to_string())
            && bob_seen_aliases.contains(&"Ally".to_string()),
        "Bob must see Alice's aliases after rename: {bob_seen_aliases:?}"
    );
    assert!(face_of(&bob_after_rename, &alice.id).is_none());

    // Owner creates a held file that Bob may not read and sets Bob's face to it: Bob is NOT
    // locked out of his own person row (read, rename, edit_aliases, set_own_face all still work).
    let (owner_held_file, owner_held_version) = create_held_note_file(
        &home,
        &owner,
        "owner-held-avatar",
        b"\x89PNG\r\n\x1a\nowner held portrait",
    );
    let owner_sets_bob = home.tell_as(
        &owner,
        json!({
            "verb": "people.set_own_face",
            "args": {
                "person": bob.id,
                "face": { "file": owner_held_file, "version": owner_held_version },
            },
        }),
    );
    assert_eq!(
        owner_sets_bob["result"]["answer"],
        "done",
        "Owner setting Bob's face to Owner's held file must succeed: {}",
        shown(&owner_sets_bob),
    );

    let bob_reads_self = home.by(&bob, "people.read", Value::Null);
    assert_eq!(label_of(&bob_reads_self, &bob.id), Some("Bob"));
    assert_eq!(aliases_of(&bob_reads_self, &bob.id), vec!["Bobby"]);
    assert!(
        face_of(&bob_reads_self, &bob.id).is_none(),
        "Bob must not see Owner's held file as his face"
    );

    let bob_renames_self = home.tell_as(
        &bob,
        json!({
            "verb": "people.rename",
            "args": { "person": bob.id, "label": "Bob Still Free" },
        }),
    );
    assert_eq!(
        bob_renames_self["result"]["answer"],
        "done",
        "Bob must not be locked out of renaming himself: {}",
        shown(&bob_renames_self),
    );
    let bob_edits_aliases = home.tell_as(
        &bob,
        json!({
            "verb": "people.edit_aliases",
            "args": { "person": bob.id, "add": ["Rob"], "remove": [] },
        }),
    );
    assert_eq!(
        bob_edits_aliases["result"]["answer"],
        "done",
        "Bob must not be locked out of editing his aliases: {}",
        shown(&bob_edits_aliases),
    );
    let bob_sets_own_face = home.tell_as(
        &bob,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": 7 },
        }),
    );
    assert_eq!(
        bob_sets_own_face["result"]["answer"],
        "done",
        "Bob must not be locked out of changing his own face: {}",
        shown(&bob_sets_own_face),
    );
    let alice_sees_bob = home.by(&alice, "people.read", Value::Null);
    assert_eq!(label_of(&alice_sees_bob, &bob.id), Some("Bob Still Free"));
    assert_eq!(face_of(&alice_sees_bob, &bob.id), Some(&json!(7)));
}

const ARTIFACTS_PACK: Name = Name::new("artifacts");
const ARTIFACTS_FILE: Name = Name::new("artifacts.file");
const ARTIFACTS_VERSION: Name = Name::new("artifacts.version");
const ARTIFACTS_READ: Name = Name::new("artifacts.read");
const ARTIFACTS_UPLOAD: Name = Name::new("artifacts.upload");
const ARTIFACTS_ROWS: Name = Name::new("artifacts.rows");

#[derive(Serialize, Deserialize)]
struct TestArtifactVersionAsked {
    artifact: RowKey,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct TestArtifactVersionRow {
    number: u64,
    hash: BlobHash,
    bytes: u64,
    before: Option<u64>,
    made_from: Option<TestArtifactVersionAsked>,
    name: String,
    media_type: String,
    archived: bool,
}

struct TestArtifactsPack {
    declaration: Declaration,
    file_kind: KindDecl,
    version_kind: KindDecl,
}

impl TestArtifactsPack {
    fn new() -> (Declaration, Self) {
        let file_kind = KindDecl::new(
            ARTIFACTS_FILE,
            TABLE_ENTITY,
            Shape::Entity { document: None },
        );
        let version_kind = KindDecl::new(ARTIFACTS_VERSION, ARTIFACTS_VERSION, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources);
        let mut d = Declaration::new(ARTIFACTS_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![file_kind.clone(), version_kind.clone()];
        d.file_kinds = vec![FileKindDecl {
            kind: ARTIFACTS_FILE,
            version_kind: ARTIFACTS_VERSION,
            number_field: "number".into(),
            bytes_field: "hash".into(),
            archived_field: "archived".into(),
            read_verb: ARTIFACTS_READ,
        }];
        d.effects = vec![EffectDecl {
            name: ARTIFACTS_ROWS,
            guarded: false,
        }];
        d.verbs = vec![
            VerbDecl::read(
                ARTIFACTS_READ,
                Name::new("artifacts.read_in"),
                Name::new("artifacts.read_out"),
            ),
            VerbDecl::write(
                ARTIFACTS_UPLOAD,
                Name::new("artifacts.upload_in"),
                Name::new("artifacts.upload_out"),
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ARTIFACTS_ROWS],
            ),
        ];
        (
            d.clone(),
            Self {
                declaration: d,
                file_kind,
                version_kind,
            },
        )
    }
}

impl CompiledBody for TestArtifactsPack {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name != ARTIFACTS_UPLOAD {
            return Ok(Answer::default());
        }
        let frame: ActInput = postcard::from_bytes(input).expect("frame");
        let bytes: Vec<u8> = postcard::from_bytes(&frame.args).expect("bytes");
        let hash = core.stage_blob(&bytes)?;
        let wcx = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            at: cx.at,
        };
        let (EntityId(file), batch) = core.memory().put_entity(
            view,
            &self.file_kind,
            &wcx,
            NewEntity {
                origin: cx.act.to_stored().to_vec(),
                place: cx.place,
                label: "avatar.png".into(),
                fields: Default::default(),
                level: level::PRIVATE,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )?;
        let vkey = RowKey::new(
            ARTIFACTS_VERSION,
            [file.to_stored().as_slice(), b"/v/", &1u64.to_be_bytes()].concat(),
        );
        let vrow = TestArtifactVersionRow {
            number: 1,
            hash,
            bytes: bytes.len() as u64,
            before: None,
            made_from: None,
            name: "avatar.png".into(),
            media_type: "image/png".into(),
            archived: false,
        };
        let vdraft = Draft::in_form(vkey.clone(), ARTIFACTS_VERSION, cx.place, &vrow)
            .expect("version draft");
        let beside = core.memory().put_table_row_in_batch(
            view,
            &self.version_kind,
            &wcx,
            vdraft,
            &[RowKey::by_id(TABLE_ENTITY, file)],
            &batch,
        )?;
        let batch = batch.and(beside).use_blob(vkey, hash);
        Ok(Answer {
            output: postcard::to_allocvec(&file).expect("file id"),
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn a_pack_whose_hash_holds_no_live_artifacts_read_is_shown_no_picture_face() {
    let home_place = Place::whole_world(Id::of(Purpose::new("test.world"), &[b"home"]));
    let (artifacts_decl, artifacts_body_v1) = TestArtifactsPack::new();
    let (caller_v1, caller_body_v1) = calling_pack::calling_any([powers::READ, people_verbs::READ]);

    let build_v1 = Build::default()
        .with_pack(artifacts_decl.clone(), artifacts_body_v1)
        .with_pack(caller_v1.clone(), caller_body_v1);
    let mut vault = Vault::open(build_v1);
    vault.never_ask_for_reversible_work();
    vault.install(&artifacts_decl);
    vault.install(&caller_v1);

    // Owner uploads a picture file and sets it as the Owner's face.
    let owner_id = vault.owner_person();
    let file_id: Id = vault.owner(
        ARTIFACTS_UPLOAD,
        &b"\x89PNG\r\n\x1a\ncard-t13-face".to_vec(),
        home_place,
    );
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

    // Upgrade caller from v1 (0.1.0) to v2 (0.2.0, a different content hash).
    let (_, artifacts_body_v2) = TestArtifactsPack::new();
    let (caller_v2_base, caller_body_v2_base) =
        calling_pack::calling_any([powers::READ, people_verbs::READ]);
    let build_v2 = Build::default()
        .with_pack(artifacts_decl.clone(), artifacts_body_v2)
        .with_pack(caller_v2_base, caller_body_v2_base)
        .linked_before(|d| {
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

    // Give caller a standing Grant for artifacts.read, verify it works while live (not yet
    // restricted to v1's old hash), then bind it in the catalogue row to v1's content hash so it
    // is an inert install Grant under v2's active hash (Card T13: !grant_counts).
    let pack_h = pack_holder(&calling_pack::PACK);
    let old_install_grant = vault.give_of_kind(
        pack_h,
        None,
        &[ARTIFACTS_READ],
        Reach::Vault,
        GrantKind::Ordinary,
    );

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

    vault.close();
    {
        let (store, mut writer) = vault.machine.closed_store_with_writer();
        let snap = store.snapshot();
        let (found, _) = read_row(&snap, &calling_pack::PACK)
            .expect("catalogue reads")
            .expect("caller catalogue row");
        let key = row_key(&calling_pack::PACK);
        let put = Batch::new()
            .expect(key.clone(), Expected::Version(found.version()))
            .put(Draft::new(
                key,
                KIND_CATALOGUE,
                found.place,
                found.body.clone(),
            ));
        let batch = grant_came_with(
            put,
            &calling_pack::PACK,
            caller_v1.content_hash(),
            old_install_grant.0,
        );
        writer
            .apply(Change::from_batch(batch, &found.stamp))
            .expect("record old_install_grant against v1 hash");
    }
    vault.reopen();

    // Confirm v2 is active and v1's standing artifacts.read Grant is inert for v2's hash.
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

    // Under v2, people.read must omit the picture face: the inert v1 Grant must not count.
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

#[test]
fn one_who_may_read_the_file_still_sets_it_as_a_face() {
    let home = Home::with(&["artifacts"]);
    home.never_ask();

    let alice = home.person("Alice");
    let bob = home.person("Bob");
    home.member(&alice);
    home.member(&bob);

    let picture = b"\x89PNG\r\n\x1a\nreadable face portrait bytes";
    let (file, version) = upload_file(&home, &alice, "readable.png", picture, Value::Null);

    let set = home.tell_as(
        &alice,
        json!({
            "verb": "people.set_own_face",
            "args": { "face": { "file": file, "version": version } },
        }),
    );
    assert_eq!(set["result"]["answer"], "done", "{}", shown(&set));

    let who = home.by(&bob, "people.read", Value::Null);
    let face = face_of(&who, &alice.id).expect("Bob sees Alice's picture face");
    assert_eq!(face["file"], file);
    assert_eq!(face["version"], version);
    assert_eq!(face["place"], home.place);

    let read_back = home.by(
        &bob,
        "artifacts.read",
        json!({
            "artifact": artifact(&face["file"]),
            "version": face["version"],
            "from": 0,
            "len": null,
        }),
    );
    let bytes: Vec<u8> = read(&read_back["bytes"]);
    assert_eq!(bytes, picture);
}
