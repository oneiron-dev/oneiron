//! Unit proofs for the Gate's open-held-row move (`memory.open_held`) and for keeping the three
//! ordinary-pack-batch invariants (`commit.rs:95,104`, `commit/check.rs:738`, `commit.rs:501`)
//! completely intact.

use super::*;
use crate::core_body::part_a::memory::{
    DELETE_OWN, FieldMatch, OPEN_HELD, OpenHeldArgs, OpenHeldDone, READ_DOCUMENT, READ_ROW, SEARCH,
    SearchHit, SearchQuery, SeenRow,
};
use crate::core_body::part_b::grant::{GIVE_ROLE, RoleArgs};
use crate::core_body::part_b::people::{
    ACCEPT, ENROL_KEY, EnrolKeyArgs, INVITE, InvitationArgs, InviteArgs, Invited,
};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, Times};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, Reach, roles};
use core_memory::stored::Body as _;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, PlaceFrom, VerbDecl, Version,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{
    EntityBody, EntityId, Holders, KIND_HOLDERS, NewEntity, Source, TABLE_ENTITY,
    TABLE_OWNER_ACCESS,
};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.open_held");
const PACK: Name = Name::new("vaultnotes");
const KIND_OPEN: Name = Name::new("vaultnotes.note");
const KIND_HELD: Name = Name::new("vaultnotes.private_note");
const VERB_WRITE: Name = Name::new("vaultnotes.write");
const VERB_FORGE_OPEN: Name = Name::new("vaultnotes.forge_open");
const VERB_FORGE_DEL_HOLDERS: Name = Name::new("vaultnotes.forge_del_holders");
const EFFECT_ROWS: Name = Name::new("vaultnotes.rows");
const FORM_WRITE: Name = Name::new("vaultnotes.write_args");
const FORM_KEY: Name = Name::new("vaultnotes.key");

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

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn home() -> Place {
    Place::whole_world(id("home world"))
}

fn test_pack_decl() -> Declaration {
    let mut open = KindDecl::new(
        KIND_OPEN,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    open.indexed.words = true;
    let held = KindDecl::new(
        KIND_HELD,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);

    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![open, held];
    d.effects = vec![core_pack_api::EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    let fx = [EFFECT_ROWS];
    d.verbs = vec![
        VerbDecl::write(
            VERB_WRITE,
            FORM_WRITE,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &fx,
        ),
        VerbDecl::write(
            VERB_FORGE_OPEN,
            FORM_KEY,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &fx,
        ),
        VerbDecl::write(
            VERB_FORGE_DEL_HOLDERS,
            FORM_KEY,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &fx,
        ),
    ];
    d.words.role_presets = vec![core_pack_api::RolePreset {
        role: roles::MEMBER,
        powers: vec![VERB_WRITE, VERB_FORGE_OPEN, VERB_FORGE_DEL_HOLDERS],
    }];
    d
}

struct TestPackBody {
    pin: Pin,
}

impl CompiledBody for TestPackBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args_bytes = core_pack_api::read_input(
            &VerbDecl::write(
                verb.clone(),
                FORM_WRITE,
                FORM_KEY,
                core_checkin::classes::REVERSIBLE_WORK,
                core_pack_api::Undo::Unstated,
                &[EFFECT_ROWS],
            ),
            &cx.place,
            input,
        )?
        .args;
        if *verb == VERB_WRITE {
            let a: WriteArgs = postcard::from_bytes(&args_bytes).expect("write args");
            let kind_name = if a.held { KIND_HELD } else { KIND_OPEN };
            let mut decl = KindDecl::new(
                kind_name.clone(),
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            );
            if a.held {
                decl = decl.read_by(ReaderRule::Holders);
            } else {
                decl.indexed.words = true;
            }
            let wcx = core_rows::memory::WriteContext {
                writer: core_rows::memory::Writer {
                    id: cx.actor.id,
                    class: core_rows::memory::WriterClass::Human,
                },
                at: cx.at,
            };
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
            let key = RowKey::by_id(TABLE_ENTITY, eid);
            return Ok(Answer {
                output: postcard::to_allocvec(&key).expect("key encodes"),
                batch,
                ..Answer::default()
            });
        }
        if *verb == VERB_FORGE_OPEN {
            // An ordinary pack batch trying to rewrite a held row into the open kind and clear
            // `readers` (or widen `readers` by drafting `readers: None`).
            let key: RowKey = postcard::from_bytes(&args_bytes).expect("key");
            let row = view.get(&key).expect("row visible to holder");
            let draft = Draft::new(key.clone(), KIND_OPEN, row.place, row.body);
            return Ok(Answer {
                output: postcard::to_allocvec(&key).expect("key"),
                batch: Batch::new().put(draft),
                ..Answer::default()
            });
        }
        if *verb == VERB_FORGE_DEL_HOLDERS {
            // An ordinary pack batch trying to delete `memory.holders`.
            let key: RowKey = postcard::from_bytes(&args_bytes).expect("key");
            let hkey = core_memory::holders_key(&key);
            return Ok(Answer {
                output: postcard::to_allocvec(&key).expect("key"),
                batch: Batch::new().delete(hkey),
                ..Answer::default()
            });
        }
        unreachable!("unexpected verb {verb}")
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Bench {
    gate: Gate,
    owner: KeyHandle,
    seq: u64,
    _folder: tempfile::TempDir,
}

impl Bench {
    fn open() -> Self {
        let decl = test_pack_decl();
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(TestPackBody { pin: decl.pin() });
        let folder = tempfile::tempdir().expect("tempdir");
        let args = OpenArgs {
            store: StoreAt::Folder(folder.path().join("vault")),
            keystore: Keystore::open(&folder.path().join("keys")).expect("keystore"),
            compiled: vec![decl.clone()],
            bodies: vec![body],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".to_string(),
            times: at(1_000),
        };
        let gate = Gate::open(args).expect("gate opens");
        let owner = gate.signing_key.expect("owner key");
        let mut bench = Self {
            gate,
            owner,
            seq: 2_000,
            _folder: folder,
        };
        // Install and activate the compiled pack.
        let install_bytes = decl.encode();
        let ans = bench.call_raw(
            owner,
            core_pack::verbs::INSTALL,
            install_bytes,
            vault_place(),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        let tick = bench.next_ms();
        let _ = bench.gate.tick(at(tick), TickBudget::default());
        bench
    }

    fn next_ms(&mut self) -> u64 {
        self.seq += 10;
        self.seq
    }

    fn call<T: Serialize>(
        &mut self,
        key: KeyHandle,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        self.call_raw(
            key,
            verb,
            postcard::to_allocvec(args).expect("args encode"),
            place,
        )
    }

    fn call_raw(&mut self, key: KeyHandle, verb: Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let ms = self.next_ms();
        let t = at(ms);
        let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
        let message = self.gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: self.gate.keystore.public(&key).expect("public key"),
            signature: self
                .gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .expect("signature"),
        };
        let from_input = self
            .gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args,
            ..ActInput::default()
        }
        .encode();
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn done_as<T: DeserializeOwned>(ans: CallAnswer) -> (T, Receipt) {
        match ans {
            CallAnswer::Done { output, receipt } => (
                postcard::from_bytes(&output).expect("output decodes"),
                receipt,
            ),
            other => panic!("expected Done, got {other:?}"),
        }
    }

    fn invite_member(&mut self, name: &str, place: Place) -> (PersonId, KeyHandle) {
        let owner = self.owner;
        let invited: Invited = Self::done_as(self.call(
            owner,
            INVITE,
            &InviteArgs {
                kind: PersonKind::Human,
                label: name.to_string(),
                lasts: 60_000,
                by_link: false,
                asks_account: false,
            },
            vault_place(),
        ))
        .0;
        let accepted = self.call(
            owner,
            ACCEPT,
            &InvitationArgs {
                invitation: invited.invitation,
            },
            vault_place(),
        );
        assert!(matches!(accepted, CallAnswer::Done { .. }), "{accepted:?}");
        let key = self.gate.keystore.generate();
        let public = self.gate.keystore.public(&key).expect("public");
        let msg = possession_message(
            self.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = self
            .gate
            .keystore
            .sign(&key, PURPOSE_KEY_POSSESSION, &msg)
            .expect("sign");
        let held = match self.call(
            owner,
            ENROL_KEY,
            &EnrolKeyArgs {
                person: invited.person,
                key: public,
                class: KeyClass::Device,
                possession: Some(possession),
            },
            vault_place(),
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held for enrol_key, got {other:?}"),
        };
        let t = at(self.next_ms());
        let _ = crate::walk::bench::confirm_held(&mut self.gate, &held, t, |gate, a, ts| {
            let call = CallId::of(&[b"confirm_enrol", name.as_bytes()]);
            let msg = gate.challenge_for(call, ts).message();
            let presented = Presented::Key {
                key: gate.keystore.public(&owner).expect("owner pub"),
                signature: gate
                    .keystore
                    .sign(&owner, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                    .expect("owner sign"),
            };
            let input = ActInput {
                args: postcard::to_allocvec(a).expect("answer args"),
                ..ActInput::default()
            }
            .encode();
            gate.call(
                CallReq {
                    call,
                    verb: crate::core_body::part_b::checkin::ANSWER,
                    input,
                    presented,
                    for_whom: None,
                    place: vault_place(),
                },
                ts,
            )
        });
        let ans = self.call(
            owner,
            GIVE_ROLE,
            &RoleArgs {
                holder: Holder::person(invited.person),
                role: roles::MEMBER,
                reach: Reach::At(place),
            },
            vault_place(),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
        (invited.person, key)
    }

    fn write_note(&mut self, who: KeyHandle, args: WriteArgs) -> RowKey {
        Self::done_as(self.call(who, VERB_WRITE, &args, home())).0
    }
}

#[test]
fn holder_opens_own_held_row_and_second_member_reads_and_searches_it() {
    let mut b = Bench::open();
    let (alice_id, alice) = b.invite_member("Alice", home());
    let (_, bob) = b.invite_member("Bob", home());

    let mut fields = BTreeMap::new();
    fields.insert("kind".into(), "memory".into());
    fields.insert("level".into(), "writer_only".into());
    let key = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-held-1".into(),
            title: "Lantern ledger".into(),
            text: "Unique harbour beacon xylophone signal".into(),
            held: true,
            source: Source::Imported,
            fields,
            written_from: Vec::new(),
        },
    );
    let entity_id = EntityId(Id::from_stored(&key.key).expect("entity id"));

    // Before opening: held in store, Bob sees nothing.
    let before_row = b.gate.store.snapshot().get(&key).expect("entity stands");
    assert_eq!(before_row.kind, KIND_HELD);
    assert!(before_row.readers.is_some());
    assert!(
        b.gate
            .store
            .snapshot()
            .get(&core_memory::holders_key(&key))
            .is_some()
    );
    let bob_row: Option<SeenRow> = Bench::done_as(b.call(bob, READ_ROW, &key, home())).0;
    assert!(bob_row.is_none());
    let bob_doc: Option<String> = Bench::done_as(b.call(bob, READ_DOCUMENT, &entity_id, home())).0;
    assert!(bob_doc.is_none());
    let bob_hits: Vec<SearchHit> = Bench::done_as(b.call(
        bob,
        SEARCH,
        &SearchQuery {
            words: Some("xylophone".into()),
            vector: None,
            tables: Vec::new(),
            limit: 10,
        },
        home(),
    ))
    .0;
    assert!(bob_hits.is_empty());

    // Holder (Alice, NOT Owner!) opens her own held row.
    let done: OpenHeldDone = Bench::done_as(b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: key.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: Some("level".into()),
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    ))
    .0;
    assert_eq!(
        done,
        OpenHeldDone {
            key: key.clone(),
            opened: true,
        }
    );

    // Store invariants after opening.
    let snap = b.gate.store.snapshot();
    let after_row = snap.get(&key).expect("entity stands");
    assert_eq!(after_row.kind, KIND_OPEN);
    assert!(after_row.readers.is_none(), "readers cleared");
    assert!(
        snap.get(&core_memory::holders_key(&key)).is_none(),
        "memory.holders removed"
    );
    assert_eq!(after_row.stamp.who, alice_id.0, "original writer preserved");
    assert!(
        after_row.stamp.when > before_row.stamp.when,
        "strictly newer stamp moment prevents two-machine version forks"
    );
    let body = after_row.body::<EntityBody>().expect("entity body");
    assert!(
        !body.fields.contains_key("level"),
        "writer_only override cleared"
    );
    assert_eq!(body.fields.get("kind").map(String::as_str), Some("memory"));
    for (_, drow) in core_memory::document_rows(&snap, entity_id) {
        assert!(drow.readers.is_none(), "document row readers cleared");
    }

    // Bob can now read, read document, and find it via shared word index.
    let bob_row: Option<SeenRow> = Bench::done_as(b.call(bob, READ_ROW, &key, home())).0;
    assert!(bob_row.is_some());
    let bob_doc: Option<String> = Bench::done_as(b.call(bob, READ_DOCUMENT, &entity_id, home())).0;
    assert_eq!(
        bob_doc.as_deref(),
        Some("Unique harbour beacon xylophone signal")
    );
    let bob_hits: Vec<SearchHit> = Bench::done_as(b.call(
        bob,
        SEARCH,
        &SearchQuery {
            words: Some("xylophone".into()),
            vector: None,
            tables: Vec::new(),
            limit: 10,
        },
        home(),
    ))
    .0;
    assert_eq!(bob_hits.len(), 1);
    assert_eq!(bob_hits[0].key, key);

    // Idempotent second call changes nothing.
    let ver_after_first = after_row.version();
    let second: OpenHeldDone = Bench::done_as(b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: key.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: Some("level".into()),
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    ))
    .0;
    assert!(!second.opened);
    assert_eq!(
        b.gate.store.snapshot().get(&key).unwrap().version(),
        ver_after_first
    );
}

#[test]
fn owner_opens_members_held_row_preserving_writer_and_writing_no_owner_access() {
    let mut b = Bench::open();
    let (alice_id, alice) = b.invite_member("Alice", home());
    let (_, bob) = b.invite_member("Bob", home());

    let key = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-carried".into(),
            title: "Carried".into(),
            text: "Owner opens carried quince transcript".into(),
            held: true,
            source: Source::Imported,
            fields: BTreeMap::from([
                ("kind".into(), "document".into()),
                ("level".into(), "writer_only".into()),
            ]),
            written_from: Vec::new(),
        },
    );
    let entity_id = EntityId(Id::from_stored(&key.key).expect("entity id"));

    let owner = b.owner;
    let done: OpenHeldDone = Bench::done_as(b.call(
        owner,
        OPEN_HELD,
        &OpenHeldArgs {
            key: key.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: Some("level".into()),
            only_if_source: Some(Source::Imported),
            only_if_field_in: Some(FieldMatch {
                field: "kind".into(),
                values: vec!["memory".into(), "document".into()],
            }),
        },
        home(),
    ))
    .0;
    assert!(done.opened);

    let snap = b.gate.store.snapshot();
    let row = snap.get(&key).expect("row");
    assert_eq!(row.stamp.who, alice_id.0, "writer stays Alice, not Owner");
    assert!(
        snap.scan(&TABLE_OWNER_ACCESS, b"").is_empty(),
        "zero memory.owner_access records written"
    );

    // Bob reads & searches it; Alice can still delete_own it (proving stamp.who == Alice).
    let bob_doc: Option<String> = Bench::done_as(b.call(bob, READ_DOCUMENT, &entity_id, home())).0;
    assert_eq!(
        bob_doc.as_deref(),
        Some("Owner opens carried quince transcript")
    );
    let del_ans = b.call(alice, DELETE_OWN, &key, home());
    assert!(
        matches!(del_ans, CallAnswer::Done { .. }),
        "original writer still deletes opened row via delete_own: {del_ans:?}"
    );
}

#[test]
fn non_holder_non_owner_is_refused_and_row_stays_held() {
    let mut b = Bench::open();
    let (_, alice) = b.invite_member("Alice", home());
    let (_, bob) = b.invite_member("Bob", home());

    let key = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-secret".into(),
            title: "Secret".into(),
            text: "Private words only Alice holds".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );

    // Bob has Member role (including powers::SHARE_OWN) at `home`, but is neither holder nor Owner.
    let ans = b.call(
        bob,
        OPEN_HELD,
        &OpenHeldArgs {
            key: key.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    );
    match ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_memory::words::NOT_SHOWN);
        }
        other => panic!("expected Refused(NOT_SHOWN), got {other:?}"),
    }

    // Row stays completely held.
    let snap = b.gate.store.snapshot();
    let row = snap.get(&key).expect("row");
    assert_eq!(row.kind, KIND_HELD);
    assert!(row.readers.is_some());
    assert!(snap.get(&core_memory::holders_key(&key)).is_some());
    let bob_row: Option<SeenRow> = Bench::done_as(b.call(bob, READ_ROW, &key, home())).0;
    assert!(bob_row.is_none());
}

#[test]
fn ordinary_pack_batches_still_cannot_widen_readers_or_mutate_or_delete_holders() {
    let mut b = Bench::open();
    let (alice_id, alice) = b.invite_member("Alice", home());
    let (_, bob) = b.invite_member("Bob", home());

    let key = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-lock-check".into(),
            title: "Locked".into(),
            text: "Must remain locked against ordinary pack batches".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );

    // 1. Ordinary pack batch rewriting the held row into KIND_OPEN with readers=None:
    //    `with_served_floor` keeps the standing `readers` (NEVER widens) and `memory.holders`
    //    stays standing, so Bob STILL cannot read it.
    let ans = b.call(alice, VERB_FORGE_OPEN, &key, home());
    // Either refused or, if applied, readers MUST NOT widen and memory.holders stays!
    let snap = b.gate.store.snapshot();
    let row = snap.get(&key).expect("row");
    assert!(
        row.readers.is_some(),
        "with_served_floor never clears or widens standing readers on an ordinary pack batch ({ans:?})"
    );
    assert!(
        snap.get(&core_memory::holders_key(&key)).is_some(),
        "ordinary pack batch never removes memory.holders"
    );
    let bob_row: Option<SeenRow> = Bench::done_as(b.call(bob, READ_ROW, &key, home())).0;
    assert!(bob_row.is_none(), "Bob still cannot read the held row");

    // 2. Ordinary pack batch attempting to delete `memory.holders`: REFUSED by `check_batch`.
    let del_holders = b.call(alice, VERB_FORGE_DEL_HOLDERS, &key, home());
    match del_holders {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, crate::words::NOT_YOUR_TABLE);
        }
        other => panic!("expected Refused(NOT_YOUR_TABLE), got {other:?}"),
    }

    // 3. Direct check of `with_served_floor` and `check_batch` / `held_rows_as_memory_made`
    //    invariants:
    //    - `with_served_floor` preserves standing `readers` even when `floor` is `None`.
    let snap = b.gate.store.snapshot();
    let standing = snap.get(&key).expect("standing");
    let rewrite = Batch::new().put(Draft::new(
        key.clone(),
        KIND_OPEN,
        standing.place,
        standing.body.clone(),
    ));
    let floored = with_served_floor(&snap, &b.gate.tables.kinds, rewrite, None, Some(alice_id.0))
        .expect("with_served_floor runs");
    let Want::Put(put) = &floored.wants[0] else {
        panic!("expected Put");
    };
    assert_eq!(
        put.readers, standing.readers,
        "with_served_floor never widens a standing held row"
    );

    //    - `refuse_drafts_naming_readers` still refuses a draft naming readers.
    let named_draft = Batch::new().put(
        Draft::new(
            key.clone(),
            KIND_OPEN,
            standing.place,
            standing.body.clone(),
        )
        .with_readers(Some(Readers::named([alice_id.0]))),
    );
    assert_eq!(
        refuse_drafts_naming_readers(&named_draft)
            .expect_err("refused")
            .word,
        super::words::DRAFT_NAMES_READERS
    );

    //    - `check_side_rows_over` still refuses mutating `memory.holders` in an ordinary pack batch.
    let forged_holders = Batch::new().put(Draft::of(
        core_memory::holders_key(&key),
        KIND_HOLDERS,
        standing.place,
        &Holders {
            named: vec![
                core_rows::memory::Holder::Person(alice_id.0),
                core_rows::memory::Holder::Person(id("other")),
            ],
        },
    ));
    let verb_decl = &b.gate.tables.verbs.get(&VERB_WRITE).expect("verb").decl;
    let err = check_side_rows_over(
        &snap,
        Within::Judged(&home()),
        &PACK,
        verb_decl,
        &forged_holders,
        &b.gate.tables,
        &|_| true,
        &crate::view::MadeByMemory::default(),
        Moment(9_999),
        &[],
        false,
    )
    .expect_err("forged memory.holders must be refused");
    assert_eq!(err.word, crate::words::NOT_YOUR_TABLE);
}

#[test]
fn guards_and_dependency_checks_protect_locked_and_derived_rows() {
    let mut b = Bench::open();
    let (_, alice) = b.invite_member("Alice", home());
    let owner = b.owner;

    // 1. Holder-locked row (UserStated, NOT Imported) skipped by `only_if_source: Some(Imported)`.
    let user_locked = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-user-locked".into(),
            title: "My lock".into(),
            text: "Explicitly locked by holder".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::from([
                ("kind".into(), "memory".into()),
                ("level".into(), "writer_only".into()),
            ]),
            written_from: Vec::new(),
        },
    );
    let skipped: OpenHeldDone = Bench::done_as(b.call(
        owner,
        OPEN_HELD,
        &OpenHeldArgs {
            key: user_locked.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: Some("level".into()),
            only_if_source: Some(Source::Imported),
            only_if_field_in: Some(FieldMatch {
                field: "kind".into(),
                values: vec!["memory".into()],
            }),
        },
        home(),
    ))
    .0;
    assert!(!skipped.opened);
    assert_eq!(
        b.gate.store.snapshot().get(&user_locked).unwrap().kind,
        KIND_HELD
    );

    // 2. Imported `diary` note skipped by `only_if_field_in` not including "diary".
    let diary = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-diary".into(),
            title: "carried JOURNAL.md".into(),
            text: "Personal journal entry".into(),
            held: true,
            source: Source::Imported,
            fields: BTreeMap::from([
                ("kind".into(), "diary".into()),
                ("level".into(), "writer_only".into()),
            ]),
            written_from: Vec::new(),
        },
    );
    let skipped_diary: OpenHeldDone = Bench::done_as(b.call(
        owner,
        OPEN_HELD,
        &OpenHeldArgs {
            key: diary.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: Some("level".into()),
            only_if_source: Some(Source::Imported),
            only_if_field_in: Some(FieldMatch {
                field: "kind".into(),
                values: vec!["memory".into(), "document".into()],
            }),
        },
        home(),
    ))
    .0;
    assert!(!skipped_diary.opened);
    assert_eq!(b.gate.store.snapshot().get(&diary).unwrap().kind, KIND_HELD);

    // 3. Row derived from a still-held source is refused from opening alone.
    let derived = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-derived".into(),
            title: "Derived".into(),
            text: "Derived from diary".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: vec![diary.clone()],
        },
    );
    let refused_derived = b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: derived.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    );
    match refused_derived {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_memory::words::SOURCE_NOT_SHOWN);
        }
        other => panic!("expected Refused(SOURCE_NOT_SHOWN), got {other:?}"),
    }
}
