//! Unit proofs for the Gate's open-held-row move (`memory.open_held`) and for keeping the three
//! ordinary-pack-batch invariants (`commit.rs:95,104`, `commit/check.rs:738`, `commit.rs:501`)
//! completely intact.

use super::*;
use crate::core_body::part_a::memory::{
    DELETE_OWN, FieldMatch, OPEN_HELD, OpenHeldArgs, OpenHeldDone, READ_DOCUMENT, READ_ROW, SeenRow,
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
    EntityId, Holders, KIND_HOLDERS, NewEntity, Source, TABLE_ENTITY, TABLE_OWNER_ACCESS,
};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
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
    open.erased_with = vec![KIND_COMP];
    let mut held = KindDecl::new(
        KIND_HELD,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);
    held.erased_with = vec![KIND_COMP];

    let mut vec_open = KindDecl::new(
        KIND_VEC_OPEN,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    vec_open.indexed.words = true;
    vec_open.indexed.vector = true;
    let vec_held = KindDecl::new(
        KIND_VEC_HELD,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);

    let comp =
        KindDecl::new(KIND_COMP, TABLE_COMP, Shape::Table).read_by(ReaderRule::ReadersOfSources);

    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![open, held, vec_open, vec_held, comp];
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
            VERB_WRITE_VEC,
            FORM_WRITE,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &fx,
        ),
        VerbDecl::write(
            VERB_PUT_COMP,
            FORM_COMP,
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
        VerbDecl::write(
            VERB_NESTED_OPEN,
            FORM_OPEN,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &fx,
        ),
        VerbDecl::write(
            VERB_PROGRAM_OPEN,
            FORM_OPEN,
            FORM_KEY,
            core_checkin::classes::REVERSIBLE_WORK,
            core_pack_api::Undo::Unstated,
            &fx,
        ),
    ];
    d.runs_caller_program = vec![VERB_PROGRAM_OPEN];
    d.words.role_presets = vec![core_pack_api::RolePreset {
        role: roles::MEMBER,
        powers: vec![
            VERB_WRITE,
            VERB_WRITE_VEC,
            VERB_PUT_COMP,
            VERB_FORGE_OPEN,
            VERB_FORGE_DEL_HOLDERS,
            VERB_NESTED_OPEN,
            VERB_PROGRAM_OPEN,
        ],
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
        if *verb == VERB_WRITE_VEC {
            let a: WriteArgs = postcard::from_bytes(&args_bytes).expect("write args");
            let kind_name = if a.held { KIND_VEC_HELD } else { KIND_VEC_OPEN };
            let mut decl = KindDecl::new(
                kind_name,
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            );
            if a.held {
                decl = decl.read_by(ReaderRule::Holders);
            } else {
                decl.indexed.words = true;
                decl.indexed.vector = true;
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
        if *verb == VERB_PUT_COMP {
            let a: PutCompArgs = postcard::from_bytes(&args_bytes).expect("comp args");
            let decl = KindDecl::new(KIND_COMP, TABLE_COMP, Shape::Table)
                .read_by(ReaderRule::ReadersOfSources);
            let wcx = core_rows::memory::WriteContext {
                writer: core_rows::memory::Writer {
                    id: cx.actor.id,
                    class: core_rows::memory::WriterClass::Human,
                },
                at: cx.at,
            };
            let draft = Draft::of(a.key.clone(), KIND_COMP, cx.place, &a.text);
            let batch = core
                .memory()
                .put_table_row(view, &decl, &wcx, draft, &a.written_from)?;
            return Ok(Answer {
                output: postcard::to_allocvec(&a.key).expect("key encodes"),
                batch,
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
        self.call_at(key, verb, args, place, None, at(ms))
    }

    fn build_req(
        &mut self,
        key: KeyHandle,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
        t: Times,
    ) -> CallReq {
        let seq = self.next_ms();
        let call = CallId::of(&[
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
            &seq.to_le_bytes(),
        ]);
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
        CallReq {
            call,
            verb,
            input,
            presented,
            for_whom,
            place,
        }
    }

    fn call_at(
        &mut self,
        key: KeyHandle,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        for_whom: Option<Holder>,
        t: Times,
    ) -> CallAnswer {
        let req = self.build_req(key, verb, args, place, for_whom, t);
        self.gate.call(req, t)
    }

    fn commit_setup(&mut self, label: &str, batch: Batch, actor: Holder, place: Place) {
        let t = at(self.next_ms());
        let plan = CommitPlan {
            header: crate::types::ActHeader {
                call: CallId::of(&[label.as_bytes(), &t.recording.0.to_le_bytes()]),
                verb: Name::new("test.setup"),
                actor,
                for_whom: actor,
                place,
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        land(&mut self.gate, plan, t, None).expect("setup commit lands");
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
fn non_writer_cannot_mutate_already_open_entity_via_clear_writer_only_field() {
    let mut b = Bench::open();
    let (alice_id, alice) = b.invite_member("Alice", home());
    let (_, bob) = b.invite_member("Bob", home());

    // Alice writes an ALREADY-OPEN entity whose field happens to equal `"writer_only"`.
    let key = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-open-note".into(),
            title: "Open Note".into(),
            text: "Shared note with a field named writer_only".into(),
            held: false,
            source: Source::UserStated,
            fields: BTreeMap::from([("level".into(), "writer_only".into())]),
            written_from: Vec::new(),
        },
    );
    let before = b.gate.store.snapshot().get(&key).expect("open entity");

    // Non-writer member Bob tries to clear `"level"` via `memory.open_held` with `open_kind: None`.
    let done: OpenHeldDone = Bench::done_as(b.call(
        bob,
        OPEN_HELD,
        &OpenHeldArgs {
            key: key.clone(),
            open_kind: None,
            clear_writer_only_field: Some("level".into()),
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    ))
    .0;
    assert!(
        !done.opened,
        "already-open entity must return opened: false"
    );

    let after = b.gate.store.snapshot().get(&key).expect("open entity");
    assert_eq!(
        after.version(),
        before.version(),
        "row must not be rewritten"
    );
    assert_eq!(after.stamp.who, alice_id.0);
    let body = after
        .body::<core_rows::memory::EntityBody>()
        .expect("entity body");
    assert_eq!(
        body.fields.get("level").map(String::as_str),
        Some("writer_only"),
        "field must remain untouched"
    );
}

#[test]
fn held_dependency_on_document_edit_or_erased_with_companion_is_refused() {
    use crate::core_body::part_a::memory::{DocumentEditForm, EDIT_DOCUMENT};

    let mut b = Bench::open();
    let (_, alice) = b.invite_member("Alice", home());
    let (_, bob) = b.invite_member("Bob", home());

    // Held source row `h_src` that stays held.
    let h_src = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-secret-src".into(),
            title: "Secret Source".into(),
            text: "Top secret passphrase".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );

    // Part A: Held note `h_doc_dep` gets a document edit with `written_from = [h_src]`.
    let h_doc_dep = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-doc-dep".into(),
            title: "Doc Dep".into(),
            text: "Initial".into(),
            held: true,
            source: Source::Imported,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );
    let eid_doc = EntityId(Id::from_stored(&h_doc_dep.key).expect("eid"));
    let edit_ans = b.call(
        alice,
        EDIT_DOCUMENT,
        &DocumentEditForm::splice(
            eid_doc,
            7,
            0,
            " carrying secret passphrase".into(),
            Source::UserStated,
            vec![h_src.clone()],
        ),
        home(),
    );
    assert!(matches!(edit_ans, CallAnswer::Done { .. }), "{edit_ans:?}");

    let open_doc_dep = b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: h_doc_dep.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    );
    match open_doc_dep {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_memory::words::SOURCE_NOT_SHOWN);
        }
        other => panic!("expected SOURCE_NOT_SHOWN for doc-edit held dependency, got {other:?}"),
    }
    assert_eq!(
        b.gate.store.snapshot().get(&h_doc_dep).expect("row").kind,
        KIND_HELD
    );

    // Part B: Held note `h_comp_dep` has an `erased_with` companion whose lineage points to `h_src`.
    let h_comp_dep = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-comp-dep".into(),
            title: "Comp Dep".into(),
            text: "Clean text".into(),
            held: true,
            source: Source::Imported,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );
    let comp_key = RowKey::new(TABLE_COMP, [h_comp_dep.key.as_slice(), b"/1"].concat());
    let put_comp = b.call(
        alice,
        VERB_PUT_COMP,
        &PutCompArgs {
            key: comp_key.clone(),
            text: "companion derived from secret".into(),
            written_from: vec![h_comp_dep.clone(), h_src.clone()],
        },
        home(),
    );
    assert!(matches!(put_comp, CallAnswer::Done { .. }), "{put_comp:?}");

    let open_comp_dep = b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: h_comp_dep.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    );
    match open_comp_dep {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_memory::words::SOURCE_NOT_SHOWN);
        }
        other => panic!("expected SOURCE_NOT_SHOWN for companion held dependency, got {other:?}"),
    }
    assert!(
        b.gate
            .store
            .snapshot()
            .get(&comp_key)
            .expect("comp")
            .readers
            .is_some()
    );

    // Part C: Held note `h_self` with an `erased_with` companion referencing ONLY `h_self`
    // (self-reference inside the opening set) opens cleanly together with its companion.
    let h_self = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-self-comp".into(),
            title: "Self Comp".into(),
            text: "Clean note".into(),
            held: true,
            source: Source::Imported,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );
    let self_comp_key = RowKey::new(TABLE_COMP, [h_self.key.as_slice(), b"/1"].concat());
    let put_self = b.call(
        alice,
        VERB_PUT_COMP,
        &PutCompArgs {
            key: self_comp_key.clone(),
            text: "companion of h_self alone".into(),
            written_from: vec![h_self.clone()],
        },
        home(),
    );
    assert!(matches!(put_self, CallAnswer::Done { .. }), "{put_self:?}");

    let open_self: OpenHeldDone = Bench::done_as(b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: h_self.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    ))
    .0;
    assert!(open_self.opened);
    let snap = b.gate.store.snapshot();
    assert_eq!(snap.get(&h_self).expect("h_self").readers, None);
    assert_eq!(snap.get(&self_comp_key).expect("comp").readers, None);
    let bob_seen: Option<SeenRow> = Bench::done_as(b.call(bob, READ_ROW, &h_self, home())).0;
    assert!(bob_seen.is_some());
}

#[test]
fn opening_vector_indexed_held_row_writes_text_revision_witness_and_stamps_text_at_or_after_source()
{
    let mut b = Bench::open();
    let (_, alice) = b.invite_member("Alice", home());
    let owner = b.owner;

    // Case 1: Owner opens Alice's vector-indexed held row when `stands.stamp.when >= times.recording`.
    let write_args = WriteArgs {
        origin: "alice-vec-owner".into(),
        title: "Vector Note".into(),
        text: "Semantic vector indexed content".into(),
        held: true,
        source: Source::Imported,
        fields: BTreeMap::new(),
        written_from: Vec::new(),
    };
    let future_t = at(90_000);
    let key_owner: RowKey = Bench::done_as(b.call_at(
        alice,
        VERB_WRITE_VEC,
        postcard::to_allocvec(&write_args).expect("args"),
        home(),
        None,
        future_t,
    ))
    .0;
    let stands_before = b.gate.store.snapshot().get(&key_owner).expect("row");
    assert_eq!(stands_before.stamp.when, Moment(90_000));

    // Call `memory.open_held` at an EARLIER `times.recording` (50_000 < 90_000)!
    let open_args_owner = OpenHeldArgs {
        key: key_owner.clone(),
        open_kind: Some(KIND_VEC_OPEN),
        clear_writer_only_field: None,
        only_if_source: None,
        only_if_field_in: None,
    };
    let earlier_t = at(50_000);
    let done_owner: OpenHeldDone = Bench::done_as(b.call_at(
        owner,
        OPEN_HELD,
        postcard::to_allocvec(&open_args_owner).expect("args"),
        home(),
        None,
        earlier_t,
    ))
    .0;
    assert!(done_owner.opened);

    let snap = b.gate.store.snapshot();
    let encoded = core_memory::index::encode_row_key(&key_owner);
    let source_row = snap.get(&key_owner).expect("opened source row");
    let text_row = snap
        .get(&core_memory::index::text_key(&encoded))
        .expect("TABLE_TEXT written on open");
    let text_entry = text_row
        .body::<core_memory::index::TextEntry>()
        .expect("TextEntry decodes");
    assert!(
        text_row.stamp.when >= source_row.stamp.when,
        "TABLE_TEXT stamp ({:?}) must be >= source_row stamp ({:?})",
        text_row.stamp.when,
        source_row.stamp.when
    );
    let entity_id = EntityId(Id::from_stored(&key_owner.key).expect("eid"));
    assert!(entity_docs_not_newer(&snap, entity_id, text_row.stamp.when));
    assert!(
        live_source_row_in_view(
            &snap,
            &b.gate.tables.kinds,
            &key_owner,
            &text_row,
            &text_entry
        )
        .is_some(),
        "live_source_row_in_view must hold after open_held"
    );
    assert!(
        matches_live_content(&snap, &key_owner, &source_row, &text_row, &text_entry),
        "matches_live_content must hold after open_held"
    );
    let expected_witness = snapshot_revision_witness(&snap, &key_owner, &text_row, &source_row)
        .expect("witness snapshot");
    assert_eq!(
        read_text_revision_witness(&snap, &encoded),
        Some(expected_witness),
        "durable TextRevisionWitness must be written for Owner-opened vector row"
    );

    // Case 2: Holder (Alice) opens her OWN vector-indexed held row (`text_row.stamp == source_row.stamp`).
    let write_args_self = WriteArgs {
        origin: "alice-vec-self".into(),
        title: "Self Vector Note".into(),
        text: "Holder opens own vector note".into(),
        held: true,
        source: Source::UserStated,
        fields: BTreeMap::new(),
        written_from: Vec::new(),
    };
    let key_self: RowKey =
        Bench::done_as(b.call(alice, VERB_WRITE_VEC, &write_args_self, home())).0;
    let done_self: OpenHeldDone = Bench::done_as(b.call(
        alice,
        OPEN_HELD,
        &OpenHeldArgs {
            key: key_self.clone(),
            open_kind: Some(KIND_VEC_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
        home(),
    ))
    .0;
    assert!(done_self.opened);
    let snap2 = b.gate.store.snapshot();
    let enc2 = core_memory::index::encode_row_key(&key_self);
    let src2 = snap2.get(&key_self).expect("src2");
    let txt2 = snap2
        .get(&core_memory::index::text_key(&enc2))
        .expect("txt2");
    assert_eq!(
        read_text_revision_witness(&snap2, &enc2),
        snapshot_revision_witness(&snap2, &key_self, &txt2, &src2),
        "durable TextRevisionWitness must be written when holder opens own vector row"
    );
}

#[test]
fn open_held_refuses_nested_pack_calls_enforces_all_readers_and_run_cut_bounds() {
    use core_decls::grant::powers;
    use core_pack_api::carry::RunCut;

    let mut b = Bench::open();
    let (alice_id, alice) = b.invite_member("Alice", home());
    let (bob_id, _bob) = b.invite_member("Bob", home());
    let owner = b.owner;

    // Give the pack `powers::SHARE_OWN` so `VERB_NESTED_OPEN` reaches `open_held_step`
    // (proving `Origin::Nested` refusal rather than a missing Grant).
    let give_pack = b.call(
        owner,
        crate::core_body::part_b::grant::GIVE,
        &core_grant::fold::Give {
            holder: core_decls::grant::pack_holder(&PACK),
            role: None,
            powers: [powers::SHARE_OWN, powers::READ].into_iter().collect(),
            reach: Reach::At(home()),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        },
        vault_place(),
    );
    assert!(
        matches!(give_pack, CallAnswer::Done { .. }),
        "{give_pack:?}"
    );

    let held_key = b.write_note(
        alice,
        WriteArgs {
            origin: "alice-nested-check".into(),
            title: "Guarded".into(),
            text: "Must not open via nested pack call or narrowed reader".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
    );
    let open_args = OpenHeldArgs {
        key: held_key.clone(),
        open_kind: Some(KIND_OPEN),
        clear_writer_only_field: None,
        only_if_source: None,
        only_if_field_in: None,
    };

    // 1. Nested pack call via `CoreCalls::call_verb` is refused with `gate.direct_only`.
    for caller in [alice, owner] {
        let nested_ans = b.call(caller, VERB_NESTED_OPEN, &open_args, home());
        match nested_ans {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, core_gate_read::carry::words::DIRECT_ONLY);
            }
            other => panic!("expected Refused(DIRECT_ONLY) for nested call_verb, got {other:?}"),
        }
        // 2. Nested `runs_caller_program` call via `CoreCalls::call_as_caller` is also refused!
        let prog_ans = b.call(caller, VERB_PROGRAM_OPEN, &open_args, home());
        match prog_ans {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, core_gate_read::carry::words::DIRECT_ONLY);
            }
            other => {
                panic!("expected Refused(DIRECT_ONLY) for runs_caller_program, got {other:?}")
            }
        }
    }
    assert_eq!(
        b.gate.store.snapshot().get(&held_key).expect("row").kind,
        KIND_HELD
    );

    // 3. Multi-reader narrowing: Owner (or holder Alice) calling `OPEN_HELD` with
    //    `for_whom = Bob` (a non-holder in `judged.readers[1..]`) is refused with `NOT_SHOWN`.
    let t = at(b.next_ms());
    let for_bob = b.call_at(
        owner,
        OPEN_HELD,
        postcard::to_allocvec(&open_args).expect("args"),
        home(),
        Some(Holder::person(bob_id)),
        t,
    );
    match for_bob {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_memory::words::NOT_SHOWN);
        }
        other => panic!("expected Refused(NOT_SHOWN) when for_whom is non-holder, got {other:?}"),
    }
    assert_eq!(
        b.gate.store.snapshot().get(&held_key).expect("row").kind,
        KIND_HELD
    );

    // 4. Active `run_cut` sight and write bounds across companions and `memory.holders` deletion.
    let sub_a = Place {
        world: home().world,
        facet: core_rows::scope::Axis::One(id("facet-a")),
        relationship: core_rows::scope::Axis::Whole,
        project: core_rows::scope::Axis::Whole,
    };
    let sub_b = Place {
        world: home().world,
        facet: core_rows::scope::Axis::One(id("facet-b")),
        relationship: core_rows::scope::Axis::Whole,
        project: core_rows::scope::Axis::Whole,
    };

    // Helper: install a live `RunCutRecord` + running `core_run` try restricting places to `sub_a`.
    let make_cut = |b: &mut Bench, label: &str, allowed_places: BTreeSet<Place>| {
        let t = at(b.next_ms());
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
                    places: Some(allowed_places),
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
    };

    let cut_a = make_cut(&mut b, "sub-a", BTreeSet::from([sub_a]));

    // 4a. Sight check: row sitting at `sub_b` (outside `cut_a`'s `sub_a`) is refused with `NOT_SHOWN`.
    let key_b: RowKey = Bench::done_as(b.call(
        alice,
        VERB_WRITE,
        &WriteArgs {
            origin: "alice-sub-b".into(),
            title: "In B".into(),
            text: "Outside cut".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
        sub_b,
    ))
    .0;
    let t = at(b.next_ms());
    let req_b = b.build_req(
        alice,
        OPEN_HELD,
        postcard::to_allocvec(&OpenHeldArgs {
            key: key_b.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        })
        .expect("args"),
        sub_a,
        None,
        t,
    );
    match crate::call::run_with_cut(&mut b.gate, req_b, cut_a, t) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_memory::words::NOT_SHOWN);
        }
        other => panic!("expected NOT_SHOWN for row outside cut sight, got {other:?}"),
    }
    assert_eq!(
        b.gate.store.snapshot().get(&key_b).expect("row").kind,
        KIND_HELD
    );

    // 4b. Write bounds across companions: row sits at `sub_a` (inside `cut_a`), while its
    //     `erased_with` companion sits at `sub_b` (outside `cut_a`) -> refused with `RUN_NARROWED`.
    let key_a_comp: RowKey = Bench::done_as(b.call(
        alice,
        VERB_WRITE,
        &WriteArgs {
            origin: "alice-sub-a-with-comp-b".into(),
            title: "In A".into(),
            text: "Inside cut".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
        sub_a,
    ))
    .0;
    let comp_outside = RowKey::new(TABLE_COMP, [key_a_comp.key.as_slice(), b"/b"].concat());
    let comp_draft = Draft::of(
        comp_outside.clone(),
        KIND_COMP,
        sub_b,
        &"companion outside cut".to_string(),
    )
    .with_readers(Some(Readers::named([alice_id.0])));
    b.commit_setup(
        "comp-outside",
        Batch::new().put(comp_draft),
        Holder::person(alice_id),
        sub_b,
    );
    let t = at(b.next_ms());
    let req_comp_out = b.build_req(
        alice,
        OPEN_HELD,
        postcard::to_allocvec(&OpenHeldArgs {
            key: key_a_comp.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        })
        .expect("args"),
        sub_a,
        None,
        t,
    );
    match crate::call::run_with_cut(&mut b.gate, req_comp_out, cut_a, t) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_gate_read::carry::words::RUN_NARROWED);
        }
        other => panic!("expected RUN_NARROWED for companion outside cut, got {other:?}"),
    }
    assert_eq!(
        b.gate.store.snapshot().get(&key_a_comp).expect("row").kind,
        KIND_HELD
    );

    // 4c. Write bounds on `memory.holders` deletion: row sits at `sub_a`, while its
    //     `memory.holders` row sits at `sub_b` -> refused with `RUN_NARROWED`.
    let key_a_holders: RowKey = Bench::done_as(b.call(
        alice,
        VERB_WRITE,
        &WriteArgs {
            origin: "alice-sub-a-holders-b".into(),
            title: "Holders Outside".into(),
            text: "Inside cut".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
        sub_a,
    ))
    .0;
    let hkey_b = core_memory::holders_key(&key_a_holders);
    let hrow_b = Draft::of(
        hkey_b.clone(),
        KIND_HOLDERS,
        sub_b,
        &Holders::of_writer(alice_id.0),
    )
    .with_readers(Some(Readers::named([alice_id.0])));
    b.commit_setup(
        "holders-outside",
        Batch::new().put(hrow_b),
        Holder::person(alice_id),
        sub_b,
    );
    let t = at(b.next_ms());
    let req_holders_out = b.build_req(
        alice,
        OPEN_HELD,
        postcard::to_allocvec(&OpenHeldArgs {
            key: key_a_holders.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        })
        .expect("args"),
        sub_a,
        None,
        t,
    );
    match crate::call::run_with_cut(&mut b.gate, req_holders_out, cut_a, t) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_gate_read::carry::words::RUN_NARROWED);
        }
        other => panic!("expected RUN_NARROWED for memory.holders outside cut, got {other:?}"),
    }
    assert_eq!(
        b.gate
            .store
            .snapshot()
            .get(&key_a_holders)
            .expect("row")
            .kind,
        KIND_HELD
    );

    // 4d. Target + companions + `memory.holders` all inside `sub_a`: succeeds under `cut_a`.
    let key_a_ok: RowKey = Bench::done_as(b.call(
        alice,
        VERB_WRITE,
        &WriteArgs {
            origin: "alice-sub-a-ok".into(),
            title: "Inside Cut OK".into(),
            text: "All within sub_a".into(),
            held: true,
            source: Source::UserStated,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
        sub_a,
    ))
    .0;
    let t = at(b.next_ms());
    let req_ok = b.build_req(
        alice,
        OPEN_HELD,
        postcard::to_allocvec(&OpenHeldArgs {
            key: key_a_ok.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        })
        .expect("args"),
        sub_a,
        None,
        t,
    );
    let done_ok: OpenHeldDone =
        Bench::done_as(crate::call::run_with_cut(&mut b.gate, req_ok, cut_a, t)).0;
    assert!(done_ok.opened);
    assert_eq!(
        b.gate.store.snapshot().get(&key_a_ok).expect("row").kind,
        KIND_OPEN
    );
}

#[test]
fn non_content_holders_row_seal_refusal_idempotency_and_holders_erased_with_companion() {
    use core_base::register::RegisterBuilder;
    use core_rows::scope::{Sight, Window};
    use core_rows::store::{Change, Stamp};
    use core_scope::reader::{Proved, reader_scope};

    let (store, mut writer) = core_store::Store::open_in_memory();
    let place = home();
    let alice = id("alice");
    let owner = id("owner");
    let machine = id("machine-1");
    let named_alice = Some(Readers::named([alice]));

    let mut reg = RegisterBuilder::<KindDecl>::new("kind");
    for k in core_memory::kinds() {
        reg.declare(&core_pack::CORE, k.name.clone(), k)
            .expect("core kind");
    }
    let mut open_ent = KindDecl::new(
        KIND_OPEN,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    open_ent.indexed.words = true;
    open_ent.erased_with = vec![KIND_TABLE_HELD];
    let mut held_ent = KindDecl::new(
        KIND_HELD,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);
    held_ent.erased_with = vec![KIND_TABLE_HELD];
    let table_held =
        KindDecl::new(KIND_TABLE_HELD, TABLE_HELD_PLAIN, Shape::Table).read_by(ReaderRule::Holders);
    let table_open = KindDecl::new(KIND_TABLE_OPEN, TABLE_HELD_PLAIN, Shape::Table)
        .read_by(ReaderRule::AnyoneInThePlace);
    for k in [open_ent, held_ent, table_held, table_open] {
        reg.declare(&PACK, k.name.clone(), k).expect("pack kind");
    }
    let kinds = reg.close();

    let alice_reader = crate::view::Reader::Value(reader_scope(
        alice,
        Moment(5_000),
        Proved::Sights(&[Sight {
            place,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    ));
    let owner_reader = crate::view::Reader::Everything {
        reader: owner,
        at: Moment(5_000),
    };
    let setup_stamp = Stamp {
        who: alice,
        when: Moment(1_000),
        basis: id("setup"),
        machine,
    };

    let apply_plan =
        |writer: &mut core_store::WriteHandle, plan: open_held::OpenHeldPlan, at_ms: u64| {
            let mut ops = plan.gate_ops;
            let stamped = Change::from_batch(
                plan.bound,
                &Stamp {
                    who: alice,
                    when: Moment(at_ms),
                    basis: id(&format!("open-basis-{at_ms}")),
                    machine,
                },
            );
            ops.extend(stamped.ops);
            writer
                .apply(Change {
                    expects: stamped.expects,
                    ops,
                })
                .expect("open plan applies");
        };

    // 1. Sealed non-content `ReaderRule::Holders` row is refused even for holder and Owner.
    let sealed_key = RowKey::by_id(TABLE_HELD_PLAIN, id("plain-sealed"));
    writer
        .apply(Change::from_batch(
            Batch::new()
                .put(
                    Draft::of(
                        sealed_key.clone(),
                        KIND_TABLE_HELD,
                        place,
                        &"sealed plain".to_string(),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        core_memory::holders_key(&sealed_key),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(alice),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(Draft::of(
                    core_memory::lineage_key(&sealed_key),
                    core_memory::shapes::KIND_LINEAGE,
                    place,
                    &core_memory::Lineage {
                        sealed: Some(core_memory::SealCause::SourceRedacted),
                        ..core_memory::Lineage::default()
                    },
                )),
            &setup_stamp,
        ))
        .expect("sealed setup");
    for reader in [&alice_reader, &owner_reader] {
        let err = plan_open_held(
            &store.snapshot(),
            &kinds,
            machine,
            id("try-sealed"),
            Moment(2_000),
            place,
            std::slice::from_ref(reader),
            true,
            &OpenHeldArgs {
                key: sealed_key.clone(),
                open_kind: Some(KIND_TABLE_OPEN),
                clear_writer_only_field: None,
                only_if_source: None,
                only_if_field_in: None,
            },
        )
        .err()
        .expect("sealed non-content row must be refused");
        assert_eq!(err.word, core_memory::words::NOT_SHOWN);
    }

    // 2. Redacted non-content `ReaderRule::Holders` row is refused even for holder and Owner.
    let redacted_key = RowKey::by_id(TABLE_HELD_PLAIN, id("plain-redacted"));
    writer
        .apply(Change::from_batch(
            Batch::new()
                .put(
                    Draft::of(
                        redacted_key.clone(),
                        KIND_TABLE_HELD,
                        place,
                        &"redacted plain".to_string(),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        core_memory::holders_key(&redacted_key),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(alice),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(Draft::of(
                    core_memory::mark_key_of(&redacted_key),
                    core_memory::shapes::KIND_REDACTION_MARK,
                    place,
                    &core_memory::Mark::Redacted { at: Moment(1_500) },
                )),
            &setup_stamp,
        ))
        .expect("redacted setup");
    for reader in [&alice_reader, &owner_reader] {
        let err = plan_open_held(
            &store.snapshot(),
            &kinds,
            machine,
            id("try-redacted"),
            Moment(2_100),
            place,
            std::slice::from_ref(reader),
            true,
            &OpenHeldArgs {
                key: redacted_key.clone(),
                open_kind: Some(KIND_TABLE_OPEN),
                clear_writer_only_field: None,
                only_if_source: None,
                only_if_field_in: None,
            },
        )
        .err()
        .expect("redacted non-content row must be refused");
        assert_eq!(err.word, core_memory::words::NOT_SHOWN);
    }

    // 3. Unsealed non-content `ReaderRule::Holders` row: first open -> `opened: true`,
    //    second open -> idempotent `opened: false` with identical row version.
    let plain_key = RowKey::by_id(TABLE_HELD_PLAIN, id("plain-unsealed"));
    writer
        .apply(Change::from_batch(
            Batch::new()
                .put(
                    Draft::of(
                        plain_key.clone(),
                        KIND_TABLE_HELD,
                        place,
                        &"openable plain".to_string(),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        core_memory::holders_key(&plain_key),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(alice),
                    )
                    .with_readers(named_alice.clone()),
                ),
            &setup_stamp,
        ))
        .expect("unsealed setup");
    let open_plain = OpenHeldArgs {
        key: plain_key.clone(),
        open_kind: Some(KIND_TABLE_OPEN),
        clear_writer_only_field: None,
        only_if_source: None,
        only_if_field_in: None,
    };
    let first = plan_open_held(
        &store.snapshot(),
        &kinds,
        machine,
        id("open-1"),
        Moment(2_200),
        place,
        std::slice::from_ref(&alice_reader),
        true,
        &open_plain,
    )
    .expect("first open succeeds");
    assert!(first.opened);
    apply_plan(&mut writer, first, 2_200);
    let snap_after_first = store.snapshot();
    let opened_row = snap_after_first.get(&plain_key).expect("opened plain row");
    assert_eq!(opened_row.kind, KIND_TABLE_OPEN);
    assert_eq!(opened_row.readers, None);
    assert_eq!(opened_row.stamp.who, alice);
    assert!(
        snap_after_first
            .get(&core_memory::holders_key(&plain_key))
            .is_none()
    );

    let second = plan_open_held(
        &store.snapshot(),
        &kinds,
        machine,
        id("open-2"),
        Moment(2_300),
        place,
        std::slice::from_ref(&alice_reader),
        true,
        &open_plain,
    )
    .expect("second open is idempotent");
    assert!(
        !second.opened,
        "second open on already-opened non-content row must return opened: false"
    );
    assert!(second.gate_ops.is_empty());
    assert!(second.bound.wants.is_empty());

    // 4. Held entity with a `ReaderRule::Holders` `erased_with` companion: opening the entity
    //    NEVER leaves the `ReaderRule::Holders` companion half-opened.
    let parent_id = EntityId(id("parent-ent"));
    let parent_key = core_memory::entity_key(parent_id);
    let parent_body = core_rows::memory::EntityBody {
        kind: KIND_HELD,
        label: "Parent".into(),
        fields: BTreeMap::new(),
        level: level::PRIVATE,
        text_version: None,
    };
    let holders_comp_key = RowKey::new(
        TABLE_HELD_PLAIN,
        [parent_key.key.as_slice(), b"/secret"].concat(),
    );
    let holders_comp_lkey = core_memory::lineage_key(&holders_comp_key);
    let holders_comp_hkey = core_memory::holders_key(&holders_comp_key);
    writer
        .apply(Change::from_batch(
            Batch::new()
                .put(
                    Draft::of(parent_key.clone(), KIND_HELD, place, &parent_body)
                        .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        core_memory::holders_key(&parent_key),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(alice),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        holders_comp_key.clone(),
                        KIND_TABLE_HELD,
                        place,
                        &"independently held companion".to_string(),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        holders_comp_hkey.clone(),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(alice),
                    )
                    .with_readers(named_alice.clone()),
                )
                .put(
                    Draft::of(
                        holders_comp_lkey.clone(),
                        core_memory::shapes::KIND_LINEAGE,
                        place,
                        &core_memory::Lineage::default(),
                    )
                    .with_readers(named_alice),
                ),
            &setup_stamp,
        ))
        .expect("parent + holders comp setup");

    let opened_parent = plan_open_held(
        &store.snapshot(),
        &kinds,
        machine,
        id("open-parent"),
        Moment(2_400),
        place,
        std::slice::from_ref(&alice_reader),
        true,
        &OpenHeldArgs {
            key: parent_key.clone(),
            open_kind: Some(KIND_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
    )
    .expect("parent opens cleanly");
    assert!(opened_parent.opened);
    apply_plan(&mut writer, opened_parent, 2_400);
    let snap = store.snapshot();
    assert_eq!(snap.get(&parent_key).expect("parent").kind, KIND_OPEN);
    let comp_row = snap.get(&holders_comp_key).expect("companion still stands");
    assert_eq!(comp_row.kind, KIND_TABLE_HELD);
    assert!(
        comp_row.readers.is_some(),
        "ReaderRule::Holders erased_with companion must not have its readers stripped"
    );
    assert!(
        snap.get(&holders_comp_lkey)
            .expect("comp lineage")
            .readers
            .is_some(),
        "companion lineage readers must stay intact"
    );
    assert!(
        snap.get(&holders_comp_hkey).is_some(),
        "companion memory.holders row must stay intact"
    );
}

// Opening a held row clears named-holder locks only, so a row under a roster floor is refused and stands unchanged.
#[test]
fn opening_a_held_row_under_a_roster_floor_is_refused() {
    use core_base::register::RegisterBuilder;
    use core_rows::store::{Change, Stamp};

    let (store, mut writer) = core_store::Store::open_in_memory();
    let place = home();
    let alice = id("alice");
    let machine = id("machine-1");
    let floored = Some(Readers::named([alice]).meet(&Readers::roster(id("room"))));

    let mut reg = RegisterBuilder::<KindDecl>::new("kind");
    for k in core_memory::kinds() {
        reg.declare(&core_pack::CORE, k.name.clone(), k)
            .expect("core kind");
    }
    let table_held =
        KindDecl::new(KIND_TABLE_HELD, TABLE_HELD_PLAIN, Shape::Table).read_by(ReaderRule::Holders);
    let table_open = KindDecl::new(KIND_TABLE_OPEN, TABLE_HELD_PLAIN, Shape::Table)
        .read_by(ReaderRule::AnyoneInThePlace);
    for k in [table_held, table_open] {
        reg.declare(&PACK, k.name.clone(), k).expect("pack kind");
    }
    let kinds = reg.close();

    let key = RowKey::by_id(TABLE_HELD_PLAIN, id("plain-floored"));
    writer
        .apply(Change::from_batch(
            Batch::new()
                .put(
                    Draft::of(
                        key.clone(),
                        KIND_TABLE_HELD,
                        place,
                        &"held under a roster floor".to_string(),
                    )
                    .with_readers(floored.clone()),
                )
                .put(
                    Draft::of(
                        core_memory::holders_key(&key),
                        KIND_HOLDERS,
                        place,
                        &Holders::of_writer(alice),
                    )
                    .with_readers(Some(Readers::named([alice]))),
                ),
            &Stamp {
                who: alice,
                when: Moment(1_000),
                basis: id("setup"),
                machine,
            },
        ))
        .expect("the floored held row stands");

    let owner_reader = crate::view::Reader::Everything {
        reader: id("owner"),
        at: Moment(5_000),
    };
    let err = plan_open_held(
        &store.snapshot(),
        &kinds,
        machine,
        id("try-floored"),
        Moment(2_000),
        place,
        std::slice::from_ref(&owner_reader),
        true,
        &OpenHeldArgs {
            key: key.clone(),
            open_kind: Some(KIND_TABLE_OPEN),
            clear_writer_only_field: None,
            only_if_source: None,
            only_if_field_in: None,
        },
    )
    .err()
    .expect("opening clears named-holder locks only, never a roster floor");
    assert_eq!(err.word, core_memory::words::WRONG_SHAPE);
    let standing = store.snapshot().get(&key).expect("the row stands");
    assert_eq!(
        standing.readers, floored,
        "the roster floor is not stripped"
    );
    assert!(
        store
            .snapshot()
            .get(&core_memory::holders_key(&key))
            .is_some(),
        "the holders row stands"
    );
}

#[test]
fn pack_catalogue_moves_with_held_rows_keep_catalogue_shared_and_pk1() {
    let mut b = Bench::open();
    let owner = b.owner;

    // Write a held entity in `memory.entity` and a held companion row in `vaultnotes.comp`.
    let (held_entity, _): (RowKey, _) = Bench::done_as(b.call(
        owner,
        VERB_WRITE,
        &WriteArgs {
            origin: "held-catalogue-move".into(),
            title: "Owner held note".into(),
            text: "secret held body for catalogue move test".into(),
            held: true,
            source: Source::Observed,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
        home(),
    ));
    let (held_comp, _): (RowKey, _) = Bench::done_as(b.call(
        owner,
        VERB_PUT_COMP,
        &PutCompArgs {
            key: RowKey::new(TABLE_COMP, b"comp-held".to_vec()),
            text: "secret companion derived from held note".into(),
            written_from: vec![held_entity.clone()],
        },
        home(),
    ));
    let snap = b.gate.store.snapshot();
    assert!(
        snap.get(&held_entity)
            .expect("held entity stands")
            .readers
            .is_some(),
        "held entity carries a readers field"
    );
    assert!(
        snap.get(&held_comp)
            .expect("held companion stands")
            .readers
            .is_some(),
        "held companion carries a readers field"
    );

    let v1_0 = test_pack_decl();
    let decl_ver = |minor: u32| {
        let mut d = test_pack_decl();
        d.version = Version::new(1, minor, 0);
        d
    };
    let assert_shared_catalogue = |gate: &Gate, expected_state: core_pack::PackState| {
        let row = gate
            .store
            .snapshot()
            .get(&core_pack::row_key(&PACK))
            .expect("catalogue row stands");
        assert!(
            row.readers.is_none(),
            "pack.catalogue row must stay shared (readers: None), got {:?}",
            row.readers
        );
        let parsed: core_pack::CatalogueRow =
            postcard::from_bytes(&row.body).expect("catalogue row decodes");
        assert_eq!(parsed.state, expected_state);
        parsed
    };
    let decode_catalogue_row = |ans: CallAnswer, expected_state: core_pack::PackState| {
        let (out, _): (crate::core_body::part_a::pack::CatalogueAnswer, _) = Bench::done_as(ans);
        let row = out.row.expect("catalogue answer carries row");
        assert_eq!(row.state, expected_state);
        row
    };

    // 1. `pack.upgrade` staging v1.1.0 then superseding with v1.2.0 (`upgrade_judged` -> `live_held_of`).
    let v1_1 = decl_ver(1);
    let row = decode_catalogue_row(
        b.call_raw(
            owner,
            core_pack::verbs::UPGRADE,
            v1_1.encode(),
            vault_place(),
        ),
        core_pack::PackState::Active,
    );
    assert_eq!(row.choice.pin, v1_0.pin());
    assert_eq!(row.upgrade.as_ref().map(|u| &u.pin), Some(&v1_1.pin()));
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Active);
    assert_eq!(stored.choice.pin, v1_0.pin());
    assert_eq!(stored.upgrade.as_ref().map(|u| &u.pin), Some(&v1_1.pin()));

    let v1_2 = decl_ver(2);
    let row = decode_catalogue_row(
        b.call_raw(
            owner,
            core_pack::verbs::UPGRADE,
            v1_2.encode(),
            vault_place(),
        ),
        core_pack::PackState::Active,
    );
    assert_eq!(row.choice.pin, v1_0.pin());
    assert_eq!(row.upgrade.as_ref().map(|u| &u.pin), Some(&v1_2.pin()));
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Active);
    assert_eq!(stored.choice.pin, v1_0.pin());
    assert_eq!(stored.upgrade.as_ref().map(|u| &u.pin), Some(&v1_2.pin()));

    // 2. `pack.accept_upgrade` dropping staged v1.2.0 while taking v1.3.0 (`accept_declared_judged` -> `live_held_of`).
    let v1_3 = decl_ver(3);
    let row = decode_catalogue_row(
        b.call_raw(
            owner,
            core_pack::verbs::ACCEPT_UPGRADE,
            v1_3.encode(),
            vault_place(),
        ),
        core_pack::PackState::Active,
    );
    assert_eq!(row.choice.pin, v1_3.pin());
    assert!(
        row.upgrade.is_none(),
        "staged v1.2 dropped: {:?}",
        row.upgrade
    );
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Active);
    assert_eq!(stored.choice.pin, v1_3.pin());
    assert!(stored.upgrade.is_none());

    // 3. `pack.accept_non_widening_upgrades` dropping staged v1.4.0 while landing compiled v1.5.0
    //    (`accept_non_widening_judged` -> `live_held_of`).
    let v1_4 = decl_ver(4);
    let row = decode_catalogue_row(
        b.call_raw(
            owner,
            core_pack::verbs::UPGRADE,
            v1_4.encode(),
            vault_place(),
        ),
        core_pack::PackState::Active,
    );
    assert_eq!(row.choice.pin, v1_3.pin());
    assert_eq!(row.upgrade.as_ref().map(|u| &u.pin), Some(&v1_4.pin()));
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Active);
    assert_eq!(stored.choice.pin, v1_3.pin());
    assert_eq!(stored.upgrade.as_ref().map(|u| &u.pin), Some(&v1_4.pin()));

    let v1_5 = decl_ver(5);
    *b.gate
        .compiled
        .iter_mut()
        .find(|d| d.name == PACK)
        .expect("bench holds PACK compiled declaration") = v1_5.clone();
    *b.gate
        .bodies
        .iter_mut()
        .find(|body| body.pin().name == PACK)
        .expect("bench holds PACK compiled body") = Arc::new(TestPackBody { pin: v1_5.pin() });
    let (batch_ans, _): (
        crate::core_body::part_a::pack::AcceptNonWideningUpgradesAnswer,
        _,
    ) = Bench::done_as(b.call(
        owner,
        core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES,
        &crate::core_body::part_a::pack::AcceptNonWideningUpgradesArgs {
            upgrades: vec![v1_5.pin()],
        },
        vault_place(),
    ));
    assert!(
        batch_ans.skipped.is_empty(),
        "accept_non_widening_upgrades skipped upgrades unexpectedly: {:?}",
        batch_ans.skipped
    );
    assert_eq!(
        batch_ans.landed,
        vec![crate::core_body::part_a::pack::LandedUpgrade {
            pack: PACK,
            from: v1_3.version.clone(),
            to: v1_5.version.clone(),
            pin: v1_5.pin(),
        }]
    );
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Active);
    assert_eq!(stored.choice.pin, v1_5.pin());
    assert!(
        stored.upgrade.is_none(),
        "staged v1.4 dropped on non-widening upgrade: {:?}",
        stored.upgrade
    );

    // 4. `pack.remove` of Active pack with held rows present and no staged upgrade attached.
    let row = decode_catalogue_row(
        b.call(owner, core_pack::verbs::REMOVE, &PACK, vault_place()),
        core_pack::PackState::Removed,
    );
    assert_eq!(row.choice.pin, v1_5.pin());
    assert!(row.upgrade.is_none());
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Removed);
    assert_eq!(stored.choice.pin, v1_5.pin());
    assert!(stored.upgrade.is_none());

    // 5. Turn `hold_code` on, reinstall as Candidate (no tick) -> `pack.replace` (`replace_judged` -> `live_held_of`).
    let (hold_on, _): (crate::core_body::part_a::setting::Change, _) = Bench::done_as(b.call(
        owner,
        crate::core_body::part_a::setting::SET,
        &core_decls::setting::SlotValue {
            key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            place: core_setting::SettingPlace::Vault,
            value: core_setting::Value::Bool(true),
        },
        vault_place(),
    ));
    assert_eq!(hold_on.direction, core_setting::Direction::Tightens);
    assert!(hold_on.signed);
    let v2_0 = {
        let mut d = test_pack_decl();
        d.version = Version::new(2, 0, 0);
        d
    };
    let row = decode_catalogue_row(
        b.call_raw(
            owner,
            core_pack::verbs::INSTALL,
            v2_0.encode(),
            vault_place(),
        ),
        core_pack::PackState::Candidate,
    );
    assert_eq!(row.choice.pin, v2_0.pin());
    assert!(row.upgrade.is_none());
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Candidate);
    assert_eq!(stored.choice.pin, v2_0.pin());
    assert!(stored.upgrade.is_none());

    let v2_1 = {
        let mut d = test_pack_decl();
        d.version = Version::new(2, 1, 0);
        d
    };
    let row = decode_catalogue_row(
        b.call_raw(
            owner,
            core_pack::verbs::REPLACE,
            v2_1.encode(),
            vault_place(),
        ),
        core_pack::PackState::Candidate,
    );
    assert_eq!(row.choice.pin, v2_1.pin());
    assert!(row.upgrade.is_none());
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Candidate);
    assert_eq!(stored.choice.pin, v2_1.pin());
    assert!(stored.upgrade.is_none());

    // 6. `pack.remove` of Candidate while held rows remain: PK1 keeps `Removed` row and `readers: None`.
    let row = decode_catalogue_row(
        b.call(owner, core_pack::verbs::REMOVE, &PACK, vault_place()),
        core_pack::PackState::Removed,
    );
    assert_eq!(row.choice.pin, v2_1.pin());
    assert!(row.upgrade.is_none());
    let stored = assert_shared_catalogue(&b.gate, core_pack::PackState::Removed);
    assert_eq!(stored.choice.pin, v2_1.pin());
    assert!(stored.upgrade.is_none());
}

#[test]
fn accept_non_widening_upgrades_keeps_catalogue_shared_with_removed_pack_holding_held_rows() {
    let mut b = Bench::open();
    let owner = b.owner;

    // Write held rows owned by `vaultnotes` under v1.0.0, then upgrade `vaultnotes` v1.0.0 ->
    // v1.1.0 (declaring no kinds, so v1.0.0 remains an older held declaration in `row.held` while
    // `choice.pin` drops `KIND_HELD` and `KIND_COMP`), install a peer pack, and remove
    // `vaultnotes`. That way `open_tables_from_judged` hits `PackState::Removed`
    // (`kinds_a_removed_pack_leaves`) with an older held declaration while rebuilding tables for
    // the peer pack's batch upgrade, and PK-1 cannot pass from `row.pin_in_force()` alone.
    let v1_0 = test_pack_decl();
    let (held_entity, _): (RowKey, _) = Bench::done_as(b.call(
        owner,
        VERB_WRITE,
        &WriteArgs {
            origin: "held-removed-peer".into(),
            title: "Owner held note for removed pack".into(),
            text: "secret held body kept after removal".into(),
            held: true,
            source: Source::Observed,
            fields: BTreeMap::new(),
            written_from: Vec::new(),
        },
        home(),
    ));
    let (held_comp, _): (RowKey, _) = Bench::done_as(b.call(
        owner,
        VERB_PUT_COMP,
        &PutCompArgs {
            key: RowKey::new(TABLE_COMP, b"comp-held-removed".to_vec()),
            text: "secret companion kept after removal".into(),
            written_from: vec![held_entity.clone()],
        },
        home(),
    ));
    let snap = b.gate.store.snapshot();
    assert!(
        snap.get(&held_entity)
            .expect("held entity stands")
            .readers
            .is_some()
    );
    assert!(
        snap.get(&held_comp)
            .expect("held companion stands")
            .readers
            .is_some()
    );

    let mut v1_1 = Declaration::new(PACK, Version::new(1, 1, 0));
    v1_1.body = BodyForm::Compiled;
    let (upgraded, _): (crate::core_body::part_a::pack::CatalogueAnswer, _) =
        Bench::done_as(b.call_raw(
            owner,
            core_pack::verbs::ACCEPT_UPGRADE,
            v1_1.encode(),
            vault_place(),
        ));
    let upgraded_row = upgraded.row.expect("upgraded vaultnotes catalogue row");
    assert_eq!(upgraded_row.state, core_pack::PackState::Active);
    assert_eq!(upgraded_row.choice.pin, v1_1.pin());
    assert!(
        upgraded_row.held.contains_key(&v1_0.content_hash()),
        "older v1.0.0 declaration stays held after accept_upgrade to v1.1.0"
    );
    assert!(
        b.gate
            .store
            .snapshot()
            .get(&core_pack::row_key(&PACK))
            .expect("upgraded vaultnotes catalogue row stands")
            .readers
            .is_none(),
        "upgraded vaultnotes pack.catalogue row stays shared"
    );
    let tick = b.next_ms();
    let _ = b.gate.tick(at(tick), TickBudget::default());

    let peer = Name::new("peerpack");
    let peer_decl = |minor: u32| {
        let mut d = Declaration::new(peer.clone(), Version::new(1, minor, 0));
        d.body = BodyForm::Compiled;
        d
    };
    let peer_v1_0 = peer_decl(0);
    b.gate.compiled.push(peer_v1_0.clone());
    b.gate.bodies.push(Arc::new(TestPackBody {
        pin: peer_v1_0.pin(),
    }));
    let (installed, _): (crate::core_body::part_a::pack::CatalogueAnswer, _) =
        Bench::done_as(b.call_raw(
            owner,
            core_pack::verbs::INSTALL,
            peer_v1_0.encode(),
            vault_place(),
        ));
    let installed_row = installed.row.expect("installed peer catalogue row");
    assert_eq!(installed_row.state, core_pack::PackState::Active);
    assert_eq!(installed_row.choice.pin, peer_v1_0.pin());
    let tick = b.next_ms();
    let _ = b.gate.tick(at(tick), TickBudget::default());

    let (removed, _): (crate::core_body::part_a::pack::CatalogueAnswer, _) =
        Bench::done_as(b.call(owner, core_pack::verbs::REMOVE, &PACK, vault_place()));
    let removed_row = removed.row.expect("removed vaultnotes catalogue row");
    assert_eq!(removed_row.state, core_pack::PackState::Removed);
    assert_eq!(removed_row.choice.pin, v1_1.pin());
    assert!(
        removed_row.held.contains_key(&v1_0.content_hash()),
        "removed vaultnotes keeps older v1.0.0 declaration in row.held"
    );
    let tick = b.next_ms();
    let _ = b.gate.tick(at(tick), TickBudget::default());

    let peer_v1_1 = peer_decl(1);
    *b.gate
        .compiled
        .iter_mut()
        .find(|d| d.name == peer)
        .expect("bench holds peer compiled declaration") = peer_v1_1.clone();
    *b.gate
        .bodies
        .iter_mut()
        .find(|body| body.pin().name == peer)
        .expect("bench holds peer compiled body") = Arc::new(TestPackBody {
        pin: peer_v1_1.pin(),
    });

    let (batch_ans, _): (
        crate::core_body::part_a::pack::AcceptNonWideningUpgradesAnswer,
        _,
    ) = Bench::done_as(b.call(
        owner,
        core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES,
        &crate::core_body::part_a::pack::AcceptNonWideningUpgradesArgs {
            upgrades: vec![peer_v1_1.pin()],
        },
        vault_place(),
    ));
    assert!(
        batch_ans.skipped.is_empty(),
        "accept_non_widening_upgrades skipped upgrades unexpectedly: {:?}",
        batch_ans.skipped
    );
    assert_eq!(
        batch_ans.landed,
        vec![crate::core_body::part_a::pack::LandedUpgrade {
            pack: peer.clone(),
            from: peer_v1_0.version.clone(),
            to: peer_v1_1.version.clone(),
            pin: peer_v1_1.pin(),
        }]
    );

    let snap = b.gate.store.snapshot();
    let peer_stored = snap
        .get(&core_pack::row_key(&peer))
        .expect("peer catalogue row stands");
    assert!(
        peer_stored.readers.is_none(),
        "peer pack.catalogue row must stay shared, got {:?}",
        peer_stored.readers
    );
    let peer_parsed: core_pack::CatalogueRow =
        postcard::from_bytes(&peer_stored.body).expect("peer catalogue row decodes");
    assert_eq!(peer_parsed.state, core_pack::PackState::Active);
    assert_eq!(peer_parsed.choice.pin, peer_v1_1.pin());
    assert!(peer_parsed.upgrade.is_none());

    let pack_stored = snap
        .get(&core_pack::row_key(&PACK))
        .expect("removed pack catalogue row stands");
    assert!(
        pack_stored.readers.is_none(),
        "removed pack.catalogue row must stay shared, got {:?}",
        pack_stored.readers
    );
    let pack_parsed: core_pack::CatalogueRow =
        postcard::from_bytes(&pack_stored.body).expect("removed pack catalogue row decodes");
    assert_eq!(pack_parsed.state, core_pack::PackState::Removed);
    assert_eq!(pack_parsed.choice.pin, v1_1.pin());
    assert!(
        pack_parsed.held.contains_key(&v1_0.content_hash()),
        "removed vaultnotes keeps older v1.0.0 declaration after peer upgrade"
    );

    let tick = b.next_ms();
    let _ = b.gate.tick(at(tick), TickBudget::default());
    assert!(
        b.gate.tables.kinds.get(&KIND_HELD).is_some(),
        "PK-1 keeps removed pack held entity kind in rebuilt tables"
    );
    assert!(
        b.gate.tables.kinds.get(&KIND_COMP).is_some(),
        "PK-1 keeps removed pack held companion kind in rebuilt tables"
    );
}
