use super::tests::members::{applied, done, refused};
use super::tests::times as at;
use super::*;
use crate::call::tests::rooted::{Vault, open_args};
use crate::core_body::part_a::memory::{
    DELETE_OWN, FieldMatch, OPEN_HELD, OpenHeldArgs, OpenHeldDone, READ_DOCUMENT, READ_ROW, SeenRow,
};
use crate::core_body::part_b::grant::{GIVE_ROLE, RoleArgs};
use crate::open::vault_place;
use crate::types::{CallAnswer, CallId};
use crate::walk::verbs::{Call, verbs as body};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, Reach, roles};
use core_memory::stored::Body as _;
use core_pack_api::{ActInput, Answer, BodyForm, Declaration, VerbDecl, Version};
use core_people::PersonId;
use core_rows::memory::{
    EntityId, Holders, KIND_HOLDERS, NewEntity, Source, TABLE_ENTITY, TABLE_OWNER_ACCESS,
};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape};
use core_secret::KeyHandle;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.open_held");
const PACK: Name = Name::new("vaultnotes");
const KIND_OPEN: Name = Name::new("vaultnotes.note");
const KIND_HELD: Name = Name::new("vaultnotes.private_note");
const KIND_VEC_OPEN: Name = Name::new("vaultnotes.vec_note");
const KIND_VEC_HELD: Name = Name::new("vaultnotes.vec_private_note");
const KIND_COMP: Name = Name::new("vaultnotes.comp");
const TABLE_COMP: Name = Name::new("vaultnotes.comp");
const KIND_TABLE_HELD: Name = Name::new("vaultnotes.held_table");
const KIND_TABLE_OPEN: Name = Name::new("vaultnotes.open_table");
const TABLE_HELD_PLAIN: Name = Name::new("vaultnotes.held_table");
const VERB_WRITE: Name = Name::new("vaultnotes.write");
const VERB_WRITE_VEC: Name = Name::new("vaultnotes.write_vec");
const VERB_PUT_COMP: Name = Name::new("vaultnotes.put_comp");
const VERB_FORGE_OPEN: Name = Name::new("vaultnotes.forge_open");
const VERB_FORGE_DEL_HOLDERS: Name = Name::new("vaultnotes.forge_del_holders");
const VERB_FORGE_READERS: Name = Name::new("vaultnotes.forge_readers");
const VERB_FORGE_HOLDERS: Name = Name::new("vaultnotes.forge_holders");
const VERB_NESTED_OPEN: Name = Name::new("vaultnotes.nested_open");
const VERB_PROGRAM_OPEN: Name = Name::new("vaultnotes.program_open");
const EFFECT_ROWS: Name = Name::new("vaultnotes.rows");
const FORM_WRITE: Name = Name::new("vaultnotes.write_args");
const FORM_COMP: Name = Name::new("vaultnotes.comp_args");
const FORM_KEY: Name = Name::new("vaultnotes.key");
const FORM_OPEN: Name = Name::new("vaultnotes.open_args");

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
struct PutCompArgs {
    key: RowKey,
    text: String,
    written_from: Vec<RowKey>,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
struct WriteArgs {
    origin: String,
    title: String,
    text: String,
    held: bool,
    source: Source,
    fields: BTreeMap<String, String>,
    written_from: Vec<RowKey>,
}

fn id(label: &str) -> Id {
    Id::of(P, &[label.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home world"))
}

impl WriteArgs {
    fn held(origin: &str, text: &str) -> Self {
        Self {
            origin: origin.into(),
            title: "Note".into(),
            text: text.into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: vec![],
        }
    }
}

fn open_as(key: &RowKey, kind: Name) -> OpenHeldArgs {
    OpenHeldArgs {
        key: key.clone(),
        open_kind: Some(kind),
        clear_writer_only_field: None,
        only_if_source: None,
        only_if_field_in: None,
    }
}

fn note_kind(held: bool, vector: bool) -> KindDecl {
    let kind = match (held, vector) {
        (true, true) => KIND_VEC_HELD,
        (true, false) => KIND_HELD,
        (false, true) => KIND_VEC_OPEN,
        (false, false) => KIND_OPEN,
    };
    let mut decl = KindDecl::new(
        kind,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    if held {
        decl = decl.read_by(ReaderRule::Holders);
    } else {
        decl.indexed.words = true;
        decl.indexed.vector = vector;
    }
    if !vector {
        decl.erased_with = vec![KIND_COMP];
    }
    decl
}

fn companion_kind() -> KindDecl {
    KindDecl::new(KIND_COMP, TABLE_COMP, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn test_pack_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        note_kind(false, false),
        note_kind(true, false),
        note_kind(false, true),
        note_kind(true, true),
        companion_kind(),
    ];
    d.effects = vec![core_pack_api::EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = [
        (VERB_WRITE, FORM_WRITE),
        (VERB_WRITE_VEC, FORM_WRITE),
        (VERB_PUT_COMP, FORM_COMP),
        (VERB_FORGE_OPEN, FORM_KEY),
        (VERB_FORGE_READERS, FORM_KEY),
        (VERB_FORGE_DEL_HOLDERS, FORM_KEY),
        (VERB_FORGE_HOLDERS, FORM_KEY),
        (VERB_NESTED_OPEN, FORM_OPEN),
        (VERB_PROGRAM_OPEN, FORM_OPEN),
    ]
    .into_iter()
    .map(|(verb, input)| {
        VerbDecl::write(
            verb,
            input,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &[EFFECT_ROWS],
        )
    })
    .collect();
    d.runs_caller_program = vec![VERB_PROGRAM_OPEN];
    d.words.role_presets = vec![core_pack_api::RolePreset {
        role: roles::MEMBER,
        powers: d.verbs.iter().map(|verb| verb.name.clone()).collect(),
    }];
    d
}

fn notes_call(
    Call {
        verb,
        context: cx,
        view,
        input,
        core,
    }: Call<'_>,
) -> Result<Answer, Refusal> {
    let entry = test_pack_decl()
        .verbs
        .into_iter()
        .find(|v| v.name == *verb)
        .expect("declared verb");
    let args_bytes = core_pack_api::read_input(&entry, &cx.place, input)?.args;
    if *verb == VERB_NESTED_OPEN || *verb == VERB_PROGRAM_OPEN {
        let inner_frame = ActInput {
            place: Some(cx.place),
            args: args_bytes,
            ..ActInput::default()
        }
        .encode();
        let res = if *verb == VERB_PROGRAM_OPEN {
            core.call_as_caller(&OPEN_HELD, &inner_frame)
        } else {
            core.call_verb(&OPEN_HELD, &inner_frame)
        };
        return match res {
            core_pack_api::InnerCall::Done(out) => Ok(Answer {
                output: out,
                ..Answer::default()
            }),
            core_pack_api::InnerCall::Refused(r) => Err(r),
            other => panic!("unexpected inner result: {other:?}"),
        };
    }
    let wcx = core_rows::memory::WriteContext {
        writer: core_rows::memory::Writer {
            id: cx.actor.id,
            class: core_rows::memory::WriterClass::Human,
        },
        at: cx.at,
    };

    let (key, batch) = if *verb == VERB_WRITE || *verb == VERB_WRITE_VEC {
        let a: WriteArgs = postcard::from_bytes(&args_bytes).unwrap();
        let decl = note_kind(a.held, *verb == VERB_WRITE_VEC);
        let new = NewEntity {
            origin: a.origin.into_bytes(),
            place: cx.place,
            label: a.title,
            fields: a.fields,
            level: level::PRIVATE,
            document: Some(a.text),
            source: a.source,
            written_from: a.written_from,
        };
        let (EntityId(eid), batch) = core.memory().put_entity(view, &decl, &wcx, new)?;

        (RowKey::by_id(TABLE_ENTITY, eid), batch)
    } else if *verb == VERB_PUT_COMP {
        let a: PutCompArgs = postcard::from_bytes(&args_bytes).unwrap();
        let draft = Draft::of(a.key.clone(), KIND_COMP, cx.place, &a.text);
        let batch =
            core.memory()
                .put_table_row(view, &companion_kind(), &wcx, draft, &a.written_from)?;
        (a.key, batch)
    } else {
        let key: RowKey = postcard::from_bytes(&args_bytes).unwrap();
        let batch = if *verb == VERB_FORGE_DEL_HOLDERS {
            Batch::new().delete(core_memory::holders_key(&key))
        } else if *verb == VERB_FORGE_HOLDERS {
            let forged = Holders {
                named: vec![
                    core_rows::memory::Holder::Person(cx.actor.id),
                    core_rows::memory::Holder::Person(id("other")),
                ],
            };
            Batch::new().put(Draft::of(
                core_memory::holders_key(&key),
                KIND_HOLDERS,
                cx.place,
                &forged,
            ))
        } else {
            let row = view.get(&key).expect("visible to holder");
            let mut draft = Draft::new(key.clone(), KIND_OPEN, row.place, row.body);
            if *verb == VERB_FORGE_READERS {
                draft = draft.with_readers(Some(Readers::named([cx.actor.id])));
            }
            Batch::new().put(draft)
        };
        (key, batch)
    };
    Ok(Answer {
        output: postcard::to_allocvec(&key).unwrap(),
        batch,
        ..Answer::default()
    })
}

fn notes() -> Vault {
    let decl = test_pack_decl();
    let code = Arc::new(body(decl.pin(), notes_call));
    Vault::installed(open_args(vec![decl], vec![code]))
}

impl Vault {
    fn commit_setup(&mut self, label: &str, batch: Batch, actor: Holder, place: Place) {
        let t = self.next_time();
        let call = CallId::of(&[label.as_bytes(), &t.recording.0.to_le_bytes()]);
        let plan = super::tests::host_plan(call, Name::new("test.setup"), actor, place, batch);
        commit_at(&mut self.gate, plan, t).expect("setup commit lands");
    }

    fn member(&mut self, name: &str) -> (PersonId, KeyHandle) {
        let (person, key) = self.invite_device(name);
        applied(self.call(
            GIVE_ROLE,
            &RoleArgs {
                holder: Holder::person(person),
                role: roles::MEMBER,
                reach: Reach::At(home()),
            },
        ));
        (person, key)
    }
    fn write_note(&mut self, who: KeyHandle, note: WriteArgs) -> RowKey {
        done(self.by(who, VERB_WRITE, &note, home()))
    }

    fn row(&self, key: &RowKey) -> core_rows::store::Row {
        self.gate.store.snapshot().get(key).expect("standing row")
    }

    fn seen(&mut self, who: KeyHandle, key: &RowKey) -> bool {
        done::<Option<SeenRow>>(self.by(who, READ_ROW, key, home())).is_some()
    }
}

#[track_caller]
fn check_open(ans: CallAnswer, key: &RowKey, opened: bool) {
    let CallAnswer::Done { output, receipt } = ans else {
        panic!("expected Done, got {ans:?}")
    };
    let result: OpenHeldDone = postcard::from_bytes(&output).unwrap();
    assert_eq!(result.key, *key);
    assert_eq!(result.opened, opened);
    assert_eq!(receipt.verb, OPEN_HELD);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
}

#[test]
fn owner_opens_members_held_row_preserving_writer_and_writing_no_owner_access() {
    let mut b = notes();
    let (alice_id, alice) = b.member("Alice");
    let (_, bob) = b.member("Bob");
    let text = "Owner opens carried quince transcript";
    let key = b.write_note(
        alice,
        WriteArgs {
            source: Source::Imported,
            fields: BTreeMap::from([
                ("kind".into(), "document".into()),
                ("level".into(), "writer_only".into()),
            ]),
            ..WriteArgs::held("alice-carried", text)
        },
    );
    let before = b.row(&key).version();

    for (source, kind, opens) in [
        (Source::UserStated, "document", false),
        (Source::Imported, "image", false),
        (Source::Imported, "document", true),
    ] {
        let args = OpenHeldArgs {
            clear_writer_only_field: Some("level".into()),
            only_if_source: Some(source),
            only_if_field_in: Some(FieldMatch {
                field: "kind".into(),
                values: vec!["memory".into(), kind.into()],
            }),
            ..open_as(&key, KIND_OPEN)
        };
        check_open(b.by(b.owner_key(), OPEN_HELD, &args, home()), &key, opens);
        if !opens {
            assert_eq!(b.row(&key).version(), before);
            assert!(!b.seen(bob, &key));
        }
    }
    let row = b.row(&key);
    assert_eq!(row.stamp.who, alice_id.0);
    assert!(
        !row.body::<core_rows::memory::EntityBody>()
            .unwrap()
            .fields
            .contains_key("level")
    );
    assert!(
        b.gate
            .store
            .snapshot()
            .scan(&TABLE_OWNER_ACCESS, b"")
            .is_empty()
    );
    let entity = EntityId(Id::from_stored(&key.key).unwrap());
    let doc: Option<String> = done(b.by(bob, READ_DOCUMENT, &entity, home()));
    assert_eq!(doc.as_deref(), Some(text));
    applied(b.by(alice, DELETE_OWN, &key, home()));
}

#[test]
fn non_holder_non_owner_is_refused_and_row_stays_held() {
    let mut b = notes();
    let (_, alice) = b.member("Alice");
    let (_, bob) = b.member("Bob");
    let key = b.write_note(
        alice,
        WriteArgs::held("secret", "Private words only Alice holds"),
    );
    refused(
        b.by(bob, OPEN_HELD, &open_as(&key, KIND_OPEN), home()),
        core_memory::words::NOT_SHOWN,
    );
    assert_eq!(b.row(&key).kind, KIND_HELD);
    assert!(b.row(&key).readers.is_some());
    assert!(
        b.gate
            .store
            .snapshot()
            .get(&core_memory::holders_key(&key))
            .is_some()
    );
    assert!(!b.seen(bob, &key));
}

#[test]
fn ordinary_pack_batches_still_cannot_widen_readers_or_mutate_or_delete_holders() {
    let mut b = notes();
    let (_, alice) = b.member("Alice");
    let (_, bob) = b.member("Bob");
    let key = b.write_note(alice, WriteArgs::held("locked", "Keep this private"));
    let readers = b.row(&key).readers;
    assert!(readers.is_some());
    let hkey = core_memory::holders_key(&key);
    let holders = b.row(&hkey).version();
    for (verb, word) in [
        (VERB_FORGE_OPEN, None),
        (VERB_FORGE_READERS, Some(super::words::DRAFT_NAMES_READERS)),
        (VERB_FORGE_HOLDERS, Some(crate::words::NOT_YOUR_TABLE)),
        (VERB_FORGE_DEL_HOLDERS, Some(crate::words::NOT_YOUR_TABLE)),
    ] {
        let ans = b.by(alice, verb, &key, home());
        if let Some(word) = word {
            refused(ans, word);
        } else {
            assert!(
                matches!(ans, CallAnswer::Done { .. } | CallAnswer::Refused { .. }),
                "{ans:?}"
            );
        }
        assert_eq!(b.row(&key).readers, readers);
        assert_eq!(b.row(&hkey).version(), holders);
        assert!(!b.seen(bob, &key));
    }
}

#[test]
fn non_writer_cannot_mutate_already_open_entity_via_clear_writer_only_field() {
    let mut b = notes();
    let (alice_id, alice) = b.member("Alice");
    let (_, bob) = b.member("Bob");
    let key = b.write_note(
        alice,
        WriteArgs {
            held: false,
            fields: BTreeMap::from([("level".into(), "writer_only".into())]),
            ..WriteArgs::held("open", "A shared note with a field named writer_only")
        },
    );
    let before = b.row(&key).version();
    let args = OpenHeldArgs {
        open_kind: None,
        clear_writer_only_field: Some("level".into()),
        ..open_as(&key, KIND_OPEN)
    };
    check_open(b.by(bob, OPEN_HELD, &args, home()), &key, false);
    let after = b.row(&key);
    assert_eq!(after.version(), before);
    assert_eq!(after.stamp.who, alice_id.0);
    let body = after.body::<core_rows::memory::EntityBody>().unwrap();
    assert_eq!(
        body.fields.get("level").map(String::as_str),
        Some("writer_only")
    );
}

#[test]
fn held_dependency_on_document_edit_or_erased_with_companion_is_refused() {
    use crate::core_body::part_a::memory::{DocumentEditForm, EDIT_DOCUMENT};
    let mut b = notes();
    let (_, alice) = b.member("Alice");
    let (_, bob) = b.member("Bob");
    let source = b.write_note(alice, WriteArgs::held("secret", "Top secret passphrase"));
    let imported = |origin| WriteArgs {
        source: Source::Imported,
        ..WriteArgs::held(origin, "Initial")
    };
    let doc = b.write_note(alice, imported("edited"));
    let edit = DocumentEditForm::splice(
        EntityId(Id::from_stored(&doc.key).unwrap()),
        7,
        0,
        " carrying secret passphrase".into(),
        Source::UserStated,
        vec![source.clone()],
    );
    applied(b.by(alice, EDIT_DOCUMENT, &edit, home()));
    refused(
        b.by(alice, OPEN_HELD, &open_as(&doc, KIND_OPEN), home()),
        core_memory::words::SOURCE_NOT_SHOWN,
    );
    assert_eq!(b.row(&doc).kind, KIND_HELD);

    for (origin, external) in [("derived", true), ("self", false)] {
        let key = b.write_note(alice, imported(origin));
        let mut written_from = vec![key.clone()];
        if external {
            written_from.push(source.clone());
        }
        let comp = RowKey::new(TABLE_COMP, [key.key.as_slice(), b"/1"].concat());
        applied(b.by(
            alice,
            VERB_PUT_COMP,
            &PutCompArgs {
                key: comp.clone(),
                text: "derived".into(),
                written_from,
            },
            home(),
        ));
        let ans = b.by(alice, OPEN_HELD, &open_as(&key, KIND_OPEN), home());
        if external {
            refused(ans, core_memory::words::SOURCE_NOT_SHOWN);
        } else {
            check_open(ans, &key, true);
        }
        for row in [&key, &comp] {
            assert_eq!(b.row(row).readers.is_some(), external);
        }
        assert_eq!(b.seen(bob, &key), !external);
    }
}

#[test]
fn opening_vector_indexed_held_row_writes_text_revision_witness_and_stamps_text_at_or_after_source()
{
    let mut b = notes();
    let (_, alice) = b.member("Alice");
    for (who, origin, source, write_ms, open_ms) in [
        (b.owner_key(), "owner", Source::Imported, 90_000, 50_000),
        (alice, "self", Source::UserStated, 5_000, 6_000),
    ] {
        let args = WriteArgs {
            source,
            ..WriteArgs::held(origin, "Semantic vector indexed content")
        };

        let t = at(write_ms);
        let req = b.device_req(alice, VERB_WRITE_VEC, &args, home(), t);
        let key: RowKey = done(b.gate.call(req, t));
        assert_eq!(b.row(&key).stamp.when, Moment(write_ms));
        let t = at(open_ms);
        let req = b.device_req(who, OPEN_HELD, &open_as(&key, KIND_VEC_OPEN), home(), t);
        check_open(b.gate.call(req, t), &key, true);
        let snap = b.gate.store.snapshot();
        let encoded = core_memory::index::encode_row_key(&key);
        let source = snap.get(&key).unwrap();
        let text = snap.get(&core_memory::index::text_key(&encoded)).unwrap();
        let entry = text.body::<core_memory::index::TextEntry>().unwrap();
        assert!(text.stamp.when >= source.stamp.when);
        let entity = EntityId(Id::from_stored(&key.key).unwrap());
        assert!(entity_docs_not_newer(&snap, entity, text.stamp.when));
        assert!(
            live_source_row_in_view(&snap, &b.gate.tables.kinds, &key, &text, &entry).is_some()
        );
        assert!(matches_live_content(&snap, &key, &source, &text, &entry));
        let expected = snapshot_revision_witness(&snap, &key, &text, &source).unwrap();
        assert_eq!(read_text_revision_witness(&snap, &encoded), Some(expected));
    }
}

fn start_cut(b: &mut Vault, alice_id: PersonId, allowed: Place) -> crate::call::run_cut::RunCutRef {
    use core_pack_api::carry::RunCut;
    let label = "sub-a";
    let t = b.next_time();
    let read = b.gate.read_state(t);
    let opening_act = id(&format!("open-act-{label}"));
    let work_kind = Name::new("vaultnotes.work");
    let work_key_bytes = label.as_bytes();
    let work = core_run::pack_work_id(&PACK, &work_kind, work_key_bytes);
    let binding = crate::call::run_cut::binding_id(work, opening_act);
    let here = crate::open::run_here(&b.gate, t);
    let cut_batch = crate::call::run_cut::open_cut(
        &read,
        crate::call::run_cut::OpenCutArgs {
            work,
            opening_act,
            opening_request: id(&format!("req-{label}")),
            pack: &PACK,
            work_kind: &work_kind,
            launch_place: home(),
            starter: Holder::person(alice_id),
            agent: alice_id.0,
            session: None,
            cut: RunCut {
                places: Some([allowed].into()),
                ..RunCut::default()
            },
            powers: None,
            seat: None,
            run_id_override: None,
            spawn: None,
            preserve_child_agent: false,
            parent: None,
            prior: None,
            hold_ceiling: None,
        },
    )
    .expect("open_cut");
    let enq_batch = core_run::NewPackWork {
        pack: &PACK,
        kind: &work_kind,
        may_be_taken_again: false,
        tried_again_on: &[],
        key: work_key_bytes,
        bytes: &[],
        place: home(),
        started_under: core_run::StartedUnder {
            act: opening_act,
            grant: None,
        },
        asker: None,
        started_by: Some(Holder::person(alice_id)),
    }
    .enqueue_about_with_cut(&read.snapshot, &here, &[], Some(binding), 60_000)
    .expect("enqueue");
    b.commit_setup(
        &format!("cut-enq-{label}"),
        cut_batch.and(enq_batch),
        Holder::person(alice_id),
        home(),
    );
    let snap_after = b.gate.store.snapshot();
    let try_id = core_run::open_try_of(&snap_after, work)
        .expect("ready try")
        .id();
    let claim_batch = core_run::claim_and_start(
        &snap_after,
        &crate::open::run_here(&b.gate, t),
        try_id,
        core_run::Holder::worker(
            core_machine::MachineId(b.gate.machine),
            alice_id.0,
            b.gate.boot,
        ),
        60_000,
        true,
        None,
    )
    .expect("claim_and_start");
    b.commit_setup(
        &format!("cut-start-{label}"),
        claim_batch,
        Holder::person(alice_id),
        home(),
    );
    crate::call::run_cut::RunCutRef {
        work: work.0,
        opening_act,
        binding,
    }
}

#[test]
fn open_held_refuses_nested_pack_calls_enforces_all_readers_and_run_cut_bounds() {
    use core_decls::grant::powers;

    let mut b = notes();
    let (alice_id, alice) = b.member("Alice");
    let (bob_id, _bob) = b.member("Bob");
    let owner = b.owner_key();

    // Give the pack `powers::SHARE_OWN` so `VERB_NESTED_OPEN` reaches `open_held_step`
    // (proving `Origin::Nested` refusal rather than a missing Grant).
    let give_pack = b.by(
        owner,
        crate::core_body::part_b::grant::GIVE,
        &core_grant::fold::Give::new(
            core_decls::grant::pack_holder(&PACK),
            None,
            [powers::SHARE_OWN, powers::READ].into(),
            Reach::At(home()),
            core_grant::GrantKind::Ordinary,
        ),
        vault_place(),
    );
    assert!(
        matches!(give_pack, CallAnswer::Done { .. }),
        "{give_pack:?}"
    );

    let key = b.write_note(alice, WriteArgs::held("guarded", "Direct callers only"));
    let args = open_as(&key, KIND_OPEN);
    for caller in [alice, owner] {
        for verb in [VERB_NESTED_OPEN, VERB_PROGRAM_OPEN] {
            refused(
                b.by(caller, verb, &args, home()),
                core_gate_read::carry::words::DIRECT_ONLY,
            );
            assert_eq!(b.row(&key).kind, KIND_HELD);
        }
    }
    let t = b.next_time();

    let mut req = b.device_req(owner, OPEN_HELD, &args, home(), t);
    req.for_whom = Some(Holder::person(bob_id));
    let ans = b.gate.call(req, t);
    refused(ans, core_memory::words::NOT_SHOWN);
    assert_eq!(b.row(&key).kind, KIND_HELD);

    let facet = |label| Place {
        facet: core_rows::scope::Axis::One(id(label)),
        ..home()
    };
    let inside = facet("facet-a");
    let outside = facet("facet-b");
    let cut = start_cut(&mut b, alice_id, inside);
    let write = |b: &mut Vault, label, place| -> RowKey {
        done(b.by(
            alice,
            VERB_WRITE,
            &WriteArgs::held(label, "Bounded by a run cut"),
            place,
        ))
    };
    let open = |b: &mut Vault, key: &RowKey| {
        let t = b.next_time();

        let req = b.device_req(alice, OPEN_HELD, &open_as(key, KIND_OPEN), inside, t);
        crate::call::run_with_cut(&mut b.gate, req, cut, t)
    };
    let key = write(&mut b, "outside", outside);
    refused(open(&mut b, &key), core_memory::words::NOT_SHOWN);
    assert_eq!(b.row(&key).kind, KIND_HELD);

    let comp = write(&mut b, "companion", inside);
    let holders = write(&mut b, "holders", inside);
    let other = RowKey::new(TABLE_COMP, [comp.key.as_slice(), b"/b"].concat());
    for (key, draft) in [
        (
            &comp,
            Draft::of(other, KIND_COMP, outside, &"companion outside cut"),
        ),
        (
            &holders,
            Draft::of(
                core_memory::holders_key(&holders),
                KIND_HOLDERS,
                outside,
                &Holders::of_writer(alice_id.0),
            ),
        ),
    ] {
        let batch = Batch::new().put(draft.with_readers(Some(Readers::named([alice_id.0]))));
        b.commit_setup("outside", batch, Holder::person(alice_id), outside);
        refused(
            open(&mut b, key),
            core_gate_read::carry::words::RUN_NARROWED,
        );
        assert_eq!(b.row(key).kind, KIND_HELD);
    }
    let key = write(&mut b, "inside", inside);
    check_open(open(&mut b, &key), &key, true);
    assert_eq!(b.row(&key).kind, KIND_OPEN);
}

// This combination can appear in a stored kind registry, but an installed pack
// cannot declare Holders for Table. Only the recovery cases need it.
fn table_notes() -> Vault {
    let mut b = notes();
    let mut kinds = core_base::register::RegisterBuilder::new("kind");
    for entry in b.gate.tables.kinds.iter() {
        let mut kind = entry.what.clone();
        if [KIND_HELD, KIND_OPEN].contains(&kind.name) {
            kind.erased_with.push(KIND_TABLE_HELD);
        }
        kinds
            .declare(&entry.owner, kind.name.clone(), kind)
            .unwrap();
    }
    for kind in [
        KindDecl::new(KIND_TABLE_HELD, TABLE_HELD_PLAIN, Shape::Table).read_by(ReaderRule::Holders),
        KindDecl::new(KIND_TABLE_OPEN, TABLE_HELD_PLAIN, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
    ] {
        kinds.declare(&PACK, kind.name.clone(), kind).unwrap();
    }
    let kinds = kinds.close();
    set_kinds(&mut b.gate, &kinds).unwrap();
    Arc::make_mut(&mut b.gate.tables).kinds = kinds;
    b
}

fn plain_row(key: &RowKey, alice: PersonId, readers: Readers) -> Batch {
    Batch::new()
        .put(Draft::of(key.clone(), KIND_TABLE_HELD, home(), &"held").with_readers(Some(readers)))
        .put(
            Draft::of(
                core_memory::holders_key(key),
                KIND_HOLDERS,
                home(),
                &Holders::of_writer(alice.0),
            )
            .with_readers(Some(Readers::named([alice.0]))),
        )
}

#[test]
fn non_content_holders_row_seal_refusal_idempotency_and_holders_erased_with_companion() {
    let mut b = table_notes();
    let (alice_id, alice) = b.member("Alice");
    let actor = Holder::person(alice_id);
    let readers = Readers::named([alice_id.0]);
    let sealed = RowKey::by_id(TABLE_HELD_PLAIN, id("sealed"));
    let redacted = RowKey::by_id(TABLE_HELD_PLAIN, id("redacted"));
    for (key, mark) in [
        (
            &sealed,
            Draft::of(
                core_memory::lineage_key(&sealed),
                core_memory::shapes::KIND_LINEAGE,
                home(),
                &core_memory::Lineage {
                    sealed: Some(core_memory::SealCause::SourceRedacted),
                    ..Default::default()
                },
            ),
        ),
        (
            &redacted,
            Draft::of(
                core_memory::mark_key_of(&redacted),
                core_memory::shapes::KIND_REDACTION_MARK,
                home(),
                &core_memory::Mark::Redacted { at: Moment(1_500) },
            ),
        ),
    ] {
        b.commit_setup(
            "locked",
            plain_row(key, alice_id, readers.clone()).put(mark),
            actor,
            home(),
        );
        for who in [alice, b.owner_key()] {
            refused(
                b.by(who, OPEN_HELD, &open_as(key, KIND_TABLE_OPEN), home()),
                core_memory::words::NOT_SHOWN,
            );
            assert_eq!(b.row(key).readers.as_ref(), Some(&readers));
        }
    }
    let key = RowKey::by_id(TABLE_HELD_PLAIN, id("unsealed"));
    b.commit_setup(
        "plain",
        plain_row(&key, alice_id, readers.clone()),
        actor,
        home(),
    );
    let args = open_as(&key, KIND_TABLE_OPEN);
    check_open(b.by(alice, OPEN_HELD, &args, home()), &key, true);
    let row = b.row(&key);
    assert_eq!(row.kind, KIND_TABLE_OPEN);
    assert_eq!(row.readers, None);
    assert_eq!(row.stamp.who, alice_id.0);
    let holders = core_memory::holders_key(&key);
    assert!(b.gate.store.snapshot().get(&holders).is_none());
    check_open(b.by(alice, OPEN_HELD, &args, home()), &key, false);
    assert_eq!(b.row(&key).version(), row.version());
    assert!(b.gate.store.snapshot().get(&holders).is_none());

    let parent = b.write_note(
        alice,
        WriteArgs::held("parent", "Parent of an independently held companion"),
    );
    let comp = RowKey::new(
        TABLE_HELD_PLAIN,
        [parent.key.as_slice(), b"/secret"].concat(),
    );
    let lineage = core_memory::lineage_key(&comp);
    let draft = Draft::of(
        lineage.clone(),
        core_memory::shapes::KIND_LINEAGE,
        home(),
        &core_memory::Lineage::default(),
    )
    .with_readers(Some(readers.clone()));
    b.commit_setup(
        "companion",
        plain_row(&comp, alice_id, readers.clone()).put(draft),
        actor,
        home(),
    );
    check_open(
        b.by(alice, OPEN_HELD, &open_as(&parent, KIND_OPEN), home()),
        &parent,
        true,
    );
    assert_eq!(b.row(&parent).kind, KIND_OPEN);
    assert_eq!(b.row(&comp).kind, KIND_TABLE_HELD);
    for key in [comp.clone(), lineage, core_memory::holders_key(&comp)] {
        assert_eq!(b.row(&key).readers.as_ref(), Some(&readers));
    }
}

#[test]
fn opening_a_held_row_under_a_roster_floor_is_refused() {
    let mut b = table_notes();
    let (alice, _) = b.member("Alice");
    for (label, floor) in [
        ("room", Readers::roster(id("room"))),
        ("band", Readers::level(level::RESTRICTED)),
    ] {
        let key = RowKey::by_id(TABLE_HELD_PLAIN, id(label));
        let readers = Readers::named([alice.0]).meet(&floor);
        b.commit_setup(
            label,
            plain_row(&key, alice, readers.clone()),
            Holder::person(alice),
            home(),
        );
        refused(
            b.by(
                b.owner_key(),
                OPEN_HELD,
                &open_as(&key, KIND_TABLE_OPEN),
                home(),
            ),
            core_memory::words::WRONG_SHAPE,
        );
        assert_eq!(b.row(&key).readers, Some(readers));
        assert!(
            b.gate
                .store
                .snapshot()
                .get(&core_memory::holders_key(&key))
                .is_some()
        );
    }
}

use crate::core_body::part_a::pack::{
    AcceptNonWideningUpgradesAnswer, AcceptNonWideningUpgradesArgs, CatalogueAnswer, LandedUpgrade,
};
use core_pack::{
    PackState::{self, Active, Candidate, Removed},
    verbs,
};

impl Vault {
    fn with_held_rows() -> Self {
        let mut b = notes();
        let key = b.write_note(
            b.owner_key(),
            WriteArgs {
                source: Source::Observed,
                ..WriteArgs::held("catalogue", "Secret note")
            },
        );
        let comp: RowKey = done(b.by(
            b.owner_key(),
            VERB_PUT_COMP,
            &PutCompArgs {
                key: RowKey::new(TABLE_COMP, b"comp-held".to_vec()),
                text: "derived from a held note".into(),
                written_from: vec![key.clone()],
            },
            home(),
        ));
        assert!(b.row(&key).readers.is_some());
        assert!(b.row(&comp).readers.is_some());
        b
    }

    fn shared(
        &self,
        state: PackState,
        chosen: &Declaration,
        pending: Option<&Declaration>,
    ) -> core_pack::CatalogueRow {
        let row = self.row(&core_pack::row_key(&chosen.name));
        assert_eq!(row.readers, None);
        let stored: core_pack::CatalogueRow = postcard::from_bytes(&row.body).unwrap();
        assert_eq!(stored.state, state);
        assert_eq!(stored.choice.pin, chosen.pin());
        assert_eq!(
            stored.upgrade.as_ref().map(|u| &u.pin),
            pending.map(Declaration::pin).as_ref()
        );
        stored
    }

    fn catalogue(
        &mut self,
        verb: Name,
        state: PackState,
        chosen: &Declaration,
        pending: Option<&Declaration>,
    ) -> core_pack::CatalogueRow {
        let ans = if verb == verbs::REMOVE {
            self.call(verb, &chosen.name)
        } else {
            self.call_at(
                verb,
                ActInput {
                    args: pending.unwrap_or(chosen).encode(),
                    ..Default::default()
                },
                vault_place(),
            )
        };
        let output: CatalogueAnswer = done(ans);
        let stored = self.shared(state, chosen, pending);
        assert_eq!(output.row.as_ref(), Some(&stored));
        stored
    }

    fn accept(&mut self, from: &Declaration, to: &Declaration) {
        *self
            .gate
            .compiled
            .iter_mut()
            .find(|d| d.name == to.name)
            .unwrap() = to.clone();
        *self
            .gate
            .bodies
            .iter_mut()
            .find(|body| body.pin().name == to.name)
            .unwrap() = Arc::new(body(to.pin(), notes_call));
        let batch: AcceptNonWideningUpgradesAnswer = done(self.by(
            self.owner_key(),
            verbs::ACCEPT_NON_WIDENING_UPGRADES,
            &AcceptNonWideningUpgradesArgs {
                upgrades: vec![to.pin()],
            },
            vault_place(),
        ));
        assert!(batch.skipped.is_empty(), "{:?}", batch.skipped);
        assert_eq!(
            batch.landed,
            vec![LandedUpgrade {
                pack: to.name.clone(),
                from: from.version.clone(),
                to: to.version.clone(),
                pin: to.pin()
            }]
        );
        self.shared(Active, to, None);
    }
}

#[test]
fn pack_catalogue_moves_with_held_rows_keep_catalogue_shared_and_pk1() {
    let mut b = Vault::with_held_rows();
    let version = |major, minor| {
        let mut d = test_pack_decl();
        d.version = Version::new(major, minor, 0);
        d
    };
    let initial = version(1, 0);
    for minor in [1, 2] {
        b.catalogue(verbs::UPGRADE, Active, &initial, Some(&version(1, minor)));
    }
    let chosen = version(1, 3);
    b.catalogue(verbs::ACCEPT_UPGRADE, Active, &chosen, None);
    b.catalogue(verbs::UPGRADE, Active, &chosen, Some(&version(1, 4)));
    let latest = version(1, 5);
    b.accept(&chosen, &latest);
    b.catalogue(verbs::REMOVE, Removed, &latest, None);

    let hold: crate::core_body::part_a::setting::Change = done(b.by(
        b.owner_key(),
        crate::core_body::part_a::setting::SET,
        &core_decls::setting::SlotValue {
            key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            place: core_setting::SettingPlace::Vault,
            value: core_setting::Value::Bool(true),
        },
        vault_place(),
    ));
    assert_eq!(hold.direction, core_setting::Direction::Tightens);
    assert!(hold.signed);
    let replacement = version(2, 1);
    b.catalogue(verbs::INSTALL, Candidate, &version(2, 0), None);
    b.catalogue(verbs::REPLACE, Candidate, &replacement, None);
    b.catalogue(verbs::REMOVE, Removed, &replacement, None);
}

#[test]
fn accept_non_widening_upgrades_keeps_catalogue_shared_with_removed_pack_holding_held_rows() {
    let mut b = Vault::with_held_rows();
    let old = test_pack_decl().content_hash();
    let empty = |name, minor| {
        let mut d = Declaration::new(name, Version::new(1, minor, 0));
        d.body = BodyForm::Compiled;
        d
    };
    let chosen = empty(PACK, 1);
    let upgraded = b.catalogue(verbs::ACCEPT_UPGRADE, Active, &chosen, None);
    assert!(upgraded.held.contains_key(&old));
    b.tick();

    let peer = empty(Name::new("peerpack"), 0);
    b.gate.compiled.push(peer.clone());
    b.gate.bodies.push(Arc::new(body(peer.pin(), notes_call)));
    b.catalogue(verbs::INSTALL, Active, &peer, None);
    b.tick();
    let removed = b.catalogue(verbs::REMOVE, Removed, &chosen, None);
    assert!(removed.held.contains_key(&old));
    b.tick();

    b.accept(&peer, &empty(peer.name.clone(), 1));
    assert!(b.shared(Removed, &chosen, None).held.contains_key(&old));
    b.tick();
    for kind in [KIND_HELD, KIND_COMP] {
        assert!(
            b.gate.tables.kinds.get(&kind).is_some(),
            "missing held kind {kind}"
        );
    }
}
