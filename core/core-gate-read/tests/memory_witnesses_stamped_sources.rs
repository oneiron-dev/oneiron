//! Integration tests for revision-exact `NarrowedView::word_sources` and Gate-written word bands
//! on Memory's lineage for approved plain-row text.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate_read::folded::Folded;
use core_gate_read::types::{ReadState, Times};
use core_gate_read::verbs::VerbTable;
use core_gate_read::view::{BodyOf, NarrowedView, Reader, WordSources, shown_id};
use core_machine::{
    MachineClass, MachineId, MachinePart, MachineRecord, MachineStanding, Residence,
};
use core_memory::shapes::{
    KIND_DELETE_MARK, KIND_DOCUMENT_EDIT, KIND_ERASE_MARK, KIND_LINEAGE, KIND_REDACTION_MARK,
};
use core_memory::stored::bytes;
use core_memory::{
    DocumentEdit, Lineage, Mark, PresenceState, SealCause, SideRows, SourceMark, WriteContext,
    Writer, WriterClass, document_key, entity_draft, entity_id, entity_key, erase_statement,
    lineage_key, lineage_of, mark_key_of, put_table_row_in_batch, seal_word_band,
    sources_read_as_the_batch_writes,
};
use core_pack::{Tables, declaration_part, put_together};
use core_pack_api::{BodyForm, Declaration, Version};
use core_replica::behind::{Level as SyncLevel, PeerWants, row_unit_for_peer};
use core_replica::holding::Carriage;
use core_replica::{Handed, decode, encode, receive};
use core_rows::memory::{EntityBody, Source, TABLE_ENTITY};
use core_rows::replica::CopyState;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{
    Batch, Change, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape, Stamp, View,
    storage_id_draft,
};
use core_scope::audience::Shown;
use core_scope::reader::Sources;
use core_scope::{ScopeValue, Sight};
use core_secret::{FileKey, Keystore};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.memory_witnesses_stamped_sources");
const PACK: Name = Name::new("notes");
const KIND_PAGE: Name = Name::new("notes.page");
const KIND_CARD: Name = Name::new("notes.card");
const KIND_RULED_CARD: Name = Name::new("notes.ruled_card");
const TABLE_CARD: Name = Name::new("notes.card");
const TABLE_RULED_CARD: Name = Name::new("notes.ruled_card");

fn id(tag: &str) -> Id {
    Id::of(P, &[tag.as_bytes()])
}

fn world(tag: &str) -> Place {
    Place::whole_world(id(tag))
}

fn stamp(when: u64, tag: &str) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(when),
        basis: id(tag),
        machine: id("machine-a"),
    }
}

fn cx(when: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("owner"),
            class: WriterClass::Human,
        },
        at: Moment(when),
    }
}

fn tables() -> Arc<Tables> {
    let mut core = declaration_part();
    core.kinds.extend(core_memory::kinds());
    let mut pack = Declaration::new(PACK, Version::new(1, 0, 0));
    pack.body = BodyForm::Compiled;
    let page = KindDecl::new(
        KIND_PAGE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    let card = KindDecl::new(KIND_CARD, TABLE_CARD, Shape::Table);
    let ruled = KindDecl {
        readers: ReaderRule::AnyoneInThePlace,
        ..KindDecl::new(KIND_RULED_CARD, TABLE_RULED_CARD, Shape::Table)
    };
    pack.kinds = vec![page, card, ruled];
    Arc::new(put_together(&core, &[pack]).expect("tables assemble"))
}

struct Vault {
    store: Store,
    write: WriteHandle,
    tables: Arc<Tables>,
}

impl Vault {
    fn new() -> Self {
        let tables = tables();
        let (store, mut write) = Store::open_in_memory();
        write.set_kinds(&tables.kinds).expect("kinds set");
        Self {
            store,
            write,
            tables,
        }
    }

    fn snap(&self) -> Snapshot {
        self.store.snapshot()
    }

    fn apply(&mut self, batch: Batch, st: &Stamp) {
        self.write
            .apply(Change::from_batch(batch, st))
            .expect("batch applies");
    }

    fn read_state(&self) -> ReadState {
        ReadState {
            snapshot: self.store.snapshot(),
            folded: Folded::empty(),
            tables: self.tables.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy-a"),
                joined: true,
            },
            machine: id("machine-a"),
            times: Times {
                recording: Moment(1000),
                authority: Moment(1000),
            },
        }
    }

    fn pack_view(&self, reader: Reader) -> NarrowedView {
        NarrowedView::new(&self.read_state(), BodyOf::Pack(PACK), reader, Vec::new())
    }

    fn core_view(&self, reader: Reader) -> NarrowedView {
        NarrowedView::new(&self.read_state(), BodyOf::Core, reader, Vec::new())
    }
}

fn owner() -> Reader {
    Reader::Everything {
        reader: id("owner"),
        at: Moment(1000),
    }
}

fn reader_with_floor(who: &str, place: Place, floor: u8) -> Reader {
    Reader::Value(ScopeValue {
        reader: id(who),
        at: Moment(1000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor,
        }],
    })
}

fn card_key(tag: &str) -> RowKey {
    RowKey::by_id(TABLE_CARD, id(tag))
}

fn card_draft(key: &RowKey, place: Place, text: &str) -> Draft {
    Draft::of(key.clone(), KIND_CARD, place, &text.to_string())
}

fn put_entity(v: &mut Vault, origin: &str, place: Place, band: u8, when: u64) -> RowKey {
    let eid = entity_id(&KIND_PAGE, origin.as_bytes());
    let mut body = EntityBody::new(KIND_PAGE, origin);
    body.level = band;
    let draft = entity_draft(eid, place, &body);
    v.apply(Batch::new().put(draft), &stamp(when, origin));
    entity_key(eid)
}

fn shown_level(ws: &WordSources, key: &RowKey) -> Option<u8> {
    let want = shown_id(key);
    ws.shown.iter().find(|s| s.row == want).map(|s| s.level)
}

fn own_kind(kind: &Name) -> bool {
    kind.is_under(&PACK)
}

#[test]
fn memory_witnesses_stamped_sources() {
    test_revision_exact_without_version_collapse();
    test_stricter_of_live_and_stored_marks_seals_and_proof();
    test_document_owner_and_edits();
    test_gate_word_band_sealing_binding_and_rejection();
    test_in_batch_and_transitive_plain_source_capture();
    test_old_positional_lineage_kept_levels_and_malformed_tails();
    test_erase_reader_restrictions_replica_carry_and_reopen();
    test_inner_commit_lineage_seals_tampering_and_edge_cases();
    test_extension_integrity_document_checks_and_in_batch_standing_marks();
    test_dag_cycles_transitive_unstamped_and_doc_owner_hardening();
}

fn test_revision_exact_without_version_collapse() {
    let mut v = Vault::new();
    let e_key = put_entity(&mut v, "rev-entity", world("wa"), level::PRIVATE, 10);
    let v1 = v.snap().get(&e_key).unwrap().version();

    let view = v.pack_view(owner());
    assert!(
        view.word_sources(&e_key, v1).is_none(),
        "unserved row is None"
    );
    let served_v1 = view.get(&e_key).expect("serves v1");
    assert_eq!(served_v1.version(), v1);
    assert!(
        view.word_sources(&e_key, id("unknown-version")).is_none(),
        "unknown version is None"
    );

    // Raise entity in an inner commit to RESTRICTED.
    let eid = entity_id(&KIND_PAGE, b"rev-entity");
    let mut body2 = EntityBody::new(KIND_PAGE, "rev-entity");
    body2.level = level::RESTRICTED;
    v.apply(
        Batch::new().put(entity_draft(eid, world("wa"), &body2)),
        &stamp(20, "rev-raise"),
    );
    let v2 = v.snap().get(&e_key).unwrap().version();
    assert_ne!(v1, v2);
    view.see_own_inner_commit(v.snap());

    assert!(view.word_sources(&e_key, v2).is_none(), "v2 not yet served");
    let ws1_before = view.word_sources(&e_key, v1).expect("v1 still resolved");
    assert_eq!(
        (ws1_before.key.clone(), ws1_before.version, ws1_before.max),
        (e_key.clone(), v1, level::PRIVATE)
    );

    let served_v2 = view.get(&e_key).expect("serves v2");
    assert_eq!(served_v2.version(), v2);
    let ws1 = view.word_sources(&e_key, v1).expect("v1 stays exact");
    let ws2 = view.word_sources(&e_key, v2).expect("v2 stays exact");
    assert_eq!((ws1.version, ws1.max), (v1, level::PRIVATE));
    assert_eq!((ws2.version, ws2.max), (v2, level::RESTRICTED));

    // Lowering in a third inner commit never approximates v2 as PUBLIC.
    let mut body3 = EntityBody::new(KIND_PAGE, "rev-entity");
    body3.level = level::PUBLIC;
    v.apply(
        Batch::new().put(entity_draft(eid, world("wa"), &body3)),
        &stamp(30, "rev-lower"),
    );
    let v3 = v.snap().get(&e_key).unwrap().version();
    view.see_own_inner_commit(v.snap());
    assert_eq!(view.get(&e_key).unwrap().version(), v3);
    assert_eq!(
        view.word_sources(&e_key, v2).unwrap().max,
        level::RESTRICTED
    );
    assert_eq!(view.word_sources(&e_key, v3).unwrap().max, level::PUBLIC);
}

fn test_stricter_of_live_and_stored_marks_seals_and_proof() {
    let mut v = Vault::new();
    let src_live_raised = put_entity(&mut v, "src-raised", world("wa"), level::PRIVATE, 10);
    let src_live_lowered = put_entity(&mut v, "src-lowered", world("wa"), level::RESTRICTED, 10);

    // Plain row derived from src_live_raised (stored PRIVATE), then raised live to RESTRICTED.
    let p_raised = card_key("p-raised");
    let mut lin = Lineage::default();
    lin.written_from.insert(src_live_raised.clone());
    lin.sources.insert(
        src_live_raised.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PRIVATE,
        },
    );
    let st1 = stamp(15, "p-raised");
    let mut b = Batch::new()
        .put(card_draft(&p_raised, world("wa"), "from raised"))
        .put(Draft::new(
            lineage_key(&p_raised),
            KIND_LINEAGE,
            world("wa"),
            bytes(&lin),
        ));
    seal_word_band(&v.snap(), &mut b, &p_raised, &st1, level::PRIVATE).expect("seals at PRIVATE");
    v.apply(b, &st1);

    // Raise live source to RESTRICTED.
    let eid = entity_id(&KIND_PAGE, b"src-raised");
    let mut body = EntityBody::new(KIND_PAGE, "src-raised");
    body.level = level::RESTRICTED;
    v.apply(
        Batch::new().put(entity_draft(eid, world("wa"), &body)),
        &stamp(20, "raise-src"),
    );

    let view = v.pack_view(owner());
    let row = view.get(&p_raised).unwrap();
    let ws = view.word_sources(&p_raised, row.version()).expect("proved");
    assert_eq!(ws.max, level::RESTRICTED);
    assert_eq!(shown_level(&ws, &src_live_raised), Some(level::RESTRICTED));

    // Plain row derived from src_live_lowered (stored RESTRICTED), then lowered live to PUBLIC.
    let p_lowered = card_key("p-lowered");
    let mut lin2 = Lineage::default();
    lin2.written_from.insert(src_live_lowered.clone());
    lin2.sources.insert(
        src_live_lowered.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::RESTRICTED,
        },
    );
    v.apply(
        Batch::new()
            .put(card_draft(&p_lowered, world("wa"), "from lowered"))
            .put(Draft::new(
                lineage_key(&p_lowered),
                KIND_LINEAGE,
                world("wa"),
                bytes(&lin2),
            )),
        &stamp(16, "p-lowered"),
    );
    let eid2 = entity_id(&KIND_PAGE, b"src-lowered");
    let mut body2 = EntityBody::new(KIND_PAGE, "src-lowered");
    body2.level = level::PUBLIC;
    v.apply(
        Batch::new().put(entity_draft(eid2, world("wa"), &body2)),
        &stamp(21, "lower-src"),
    );

    let view2 = v.pack_view(owner());
    let row2 = view2.get(&p_lowered).unwrap();
    let ws2 = view2
        .word_sources(&p_lowered, row2.version())
        .expect("proved");
    assert_eq!(
        ws2.max,
        level::RESTRICTED,
        "stricter stored reading retained"
    );
    assert_eq!(
        shown_level(&ws2, &src_live_lowered),
        Some(level::RESTRICTED)
    );

    // Source seals: Redacted -> proved SEALED; Erased / Dropped / Unknown -> None (never SEALED).
    let src_red = put_entity(&mut v, "src-red", world("wa"), level::PUBLIC, 10);
    let p_red = card_key("p-red");
    let mut lin_red = Lineage::default();
    lin_red.written_from.insert(src_red.clone());
    lin_red.sources.insert(
        src_red.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PUBLIC,
        },
    );
    v.apply(
        Batch::new()
            .put(card_draft(&p_red, world("wa"), "redacted src"))
            .put(Draft::new(
                lineage_key(&p_red),
                KIND_LINEAGE,
                world("wa"),
                bytes(&lin_red),
            ))
            .put(Draft::of(
                mark_key_of(&src_red),
                KIND_REDACTION_MARK,
                world("wa"),
                &Mark::Redacted { at: Moment(25) },
            )),
        &stamp(25, "redacted"),
    );
    let view_red = v.pack_view(owner());
    let r_red = view_red.get(&p_red).unwrap();
    let ws_red = view_red
        .word_sources(&p_red, r_red.version())
        .expect("redacted is proved SEALED");
    assert_eq!(ws_red.max, level::SEALED);

    // Live Mark::Erased on source -> None (Unproved, not proved SEALED).
    let src_er = put_entity(&mut v, "src-er", world("wa"), level::PUBLIC, 10);
    let p_er = card_key("p-er");
    let mut lin_er = Lineage::default();
    lin_er.written_from.insert(src_er.clone());
    lin_er.sources.insert(
        src_er.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PUBLIC,
        },
    );
    v.apply(
        Batch::new()
            .put(card_draft(&p_er, world("wa"), "erased src"))
            .put(Draft::new(
                lineage_key(&p_er),
                KIND_LINEAGE,
                world("wa"),
                bytes(&lin_er),
            ))
            .put(Draft::of(
                mark_key_of(&src_er),
                KIND_ERASE_MARK,
                world("wa"),
                &Mark::Erased {
                    at: Moment(26),
                    case: src_er.clone(),
                    stage: PresenceState::ErasedSweepOwed,
                    detail: None,
                    kind: Some(KIND_PAGE),
                },
            )),
        &stamp(26, "erased"),
    );
    let view_er = v.pack_view(owner());
    let r_er = view_er.get(&p_er).unwrap();
    assert!(
        view_er.word_sources(&p_er, r_er.version()).is_none(),
        "erased source is unproved"
    );
    assert_eq!(view_er.sources(), Sources::Unproved);

    // Live Mark::Deleted { by_retention: true } on source -> None (Unproved).
    let src_drop = put_entity(&mut v, "src-drop", world("wa"), level::PUBLIC, 10);
    let p_drop = card_key("p-drop");
    let mut lin_drop = Lineage::default();
    lin_drop.written_from.insert(src_drop.clone());
    lin_drop.sources.insert(
        src_drop.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PUBLIC,
        },
    );
    v.apply(
        Batch::new()
            .put(card_draft(&p_drop, world("wa"), "dropped src"))
            .put(Draft::new(
                lineage_key(&p_drop),
                KIND_LINEAGE,
                world("wa"),
                bytes(&lin_drop),
            ))
            .put(Draft::of(
                mark_key_of(&src_drop),
                KIND_DELETE_MARK,
                world("wa"),
                &Mark::Deleted {
                    at: Moment(27),
                    by_retention: true,
                    parts: Vec::new(),
                    kind: Some(KIND_PAGE),
                },
            )),
        &stamp(27, "dropped"),
    );
    let view_drop = v.pack_view(owner());
    let r_drop = view_drop.get(&p_drop).unwrap();
    assert!(
        view_drop.word_sources(&p_drop, r_drop.version()).is_none(),
        "retention drop is unproved"
    );

    // Sealed by SourceErased / SourceDropped / Unknown in lineage -> None.
    for (tag, cause, unknown) in [
        ("seal-er", Some(SealCause::SourceErased), false),
        ("seal-dr", Some(SealCause::SourceDropped), false),
        ("src-unk", None, true),
    ] {
        let k = card_key(tag);
        let mut l = Lineage::default();
        l.written_from.insert(src_live_raised.clone());
        l.sources.insert(
            src_live_raised.clone(),
            if unknown {
                SourceMark::Unknown
            } else {
                SourceMark::Seen {
                    place: world("wa"),
                    written: Moment(10),
                    level: level::PUBLIC,
                }
            },
        );
        l.sealed = cause;
        v.apply(
            Batch::new()
                .put(card_draft(&k, world("wa"), tag))
                .put(Draft::new(
                    lineage_key(&k),
                    KIND_LINEAGE,
                    world("wa"),
                    bytes(&l),
                )),
            &stamp(28, tag),
        );
        let vw = v.pack_view(owner());
        let r = vw.get(&k).unwrap();
        assert!(
            vw.word_sources(&k, r.version()).is_none(),
            "{tag} must be None"
        );
        assert_eq!(
            vw.sources(),
            Sources::Unproved,
            "{tag} sources must be Unproved"
        );
    }
}

fn test_document_owner_and_edits() {
    let mut v = Vault::new();
    let secret_src = put_entity(&mut v, "doc-secret-src", world("wa"), level::RESTRICTED, 10);
    let eid = entity_id(&KIND_PAGE, b"doc-owner");
    let e_key = entity_key(eid);
    let mut e_body = EntityBody::new(KIND_PAGE, "doc-owner");
    e_body.level = level::PUBLIC;
    let d_key = document_key(eid, 1, id("owner"));
    let edit = DocumentEdit {
        entity: eid,
        offset: 0,
        remove: 0,
        insert: "derived edit text".into(),
        writer: cx(15).writer,
        source: Source::UserStated,
        follows: None,
    };
    let mut d_lin = Lineage::default();
    d_lin.written_from.insert(secret_src.clone());
    d_lin.sources.insert(
        secret_src.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::RESTRICTED,
        },
    );
    v.apply(
        Batch::new()
            .put(entity_draft(eid, world("wa"), &e_body))
            .put(Draft::of(
                d_key.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &edit,
            ))
            .put(Draft::new(
                lineage_key(&d_key),
                KIND_LINEAGE,
                world("wa"),
                bytes(&d_lin),
            )),
        &stamp(15, "doc-put"),
    );

    let view = v.pack_view(owner());
    let d_row = view.get(&d_key).expect("edit served");
    let ws_doc = view
        .word_sources(&d_key, d_row.version())
        .expect("doc group proved");
    assert_eq!(ws_doc.max, level::RESTRICTED);
    assert!(
        shown_level(&ws_doc, &e_key).is_some(),
        "owner entity in doc group"
    );
    assert_eq!(shown_level(&ws_doc, &secret_src), Some(level::RESTRICTED));

    let e_row = view.get(&e_key).expect("entity served");
    let ws_ent = view
        .word_sources(&e_key, e_row.version())
        .expect("entity group proved");
    assert_eq!(
        ws_ent.max,
        level::RESTRICTED,
        "entity group includes edit lineage"
    );
    assert!(
        shown_level(&ws_ent, &d_key).is_some(),
        "edit in entity group"
    );
    assert_eq!(shown_level(&ws_ent, &secret_src), Some(level::RESTRICTED));

    // Document edit served when owner entity was RESTRICTED retains RESTRICTED even if owner is
    // lowered to PUBLIC in an inner commit while edit revision is unchanged.
    let eid2 = entity_id(&KIND_PAGE, b"doc-owner-lower");
    let mut e2_body = EntityBody::new(KIND_PAGE, "doc-owner-lower");
    e2_body.level = level::RESTRICTED;
    let d2_key = document_key(eid2, 1, id("owner"));
    let edit2 = DocumentEdit {
        entity: eid2,
        offset: 0,
        remove: 0,
        insert: "restricted doc text".into(),
        writer: cx(16).writer,
        source: Source::UserStated,
        follows: None,
    };
    v.apply(
        Batch::new()
            .put(entity_draft(eid2, world("wa"), &e2_body))
            .put(Draft::of(
                d2_key.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &edit2,
            )),
        &stamp(16, "doc2-put"),
    );
    let view2 = v.pack_view(owner());
    let d2_row = view2.get(&d2_key).expect("edit2 served");
    e2_body.level = level::PUBLIC;
    v.apply(
        Batch::new().put(entity_draft(eid2, world("wa"), &e2_body)),
        &stamp(17, "doc2-lower"),
    );
    view2.see_own_inner_commit(v.snap());
    assert_eq!(
        view2.word_sources(&d2_key, d2_row.version()).unwrap().max,
        level::RESTRICTED,
        "stricter owner level at serve time retained"
    );
}

fn test_gate_word_band_sealing_binding_and_rejection() {
    let mut v = Vault::new();

    // 1. Existing plain row stays UNSTAMPED, even if its body bytes look like a PUBLIC EntityBody.
    let masquerade = card_key("masquerade");
    let mut fake_ent = EntityBody::new(KIND_PAGE, "looks public");
    fake_ent.level = level::PUBLIC;
    v.apply(
        Batch::new().put(Draft::of(
            masquerade.clone(),
            KIND_CARD,
            world("wa"),
            &fake_ent,
        )),
        &stamp(10, "masq"),
    );
    let view = v.pack_view(owner());
    let m_row = view.get(&masquerade).unwrap();
    let m_ws = view.word_sources(&masquerade, m_row.version()).unwrap();
    assert_eq!(m_ws.max, level::UNSTAMPED);
    assert_eq!(
        view.shown()
            .iter()
            .find(|s| s.row == shown_id(&masquerade))
            .map(|s| s.level),
        Some(level::UNSTAMPED)
    );

    // 2. seal_word_band refuses non-plain table, absent row, or band below effective inputs.
    let ent_key = put_entity(&mut v, "private-src", world("wa"), level::PRIVATE, 10);
    let mut non_plain = Batch::new().put(entity_draft(
        entity_id(&KIND_PAGE, b"np"),
        world("wa"),
        &fake_ent,
    ));
    assert!(
        seal_word_band(
            &v.snap(),
            &mut non_plain,
            &entity_key(entity_id(&KIND_PAGE, b"np")),
            &stamp(11, "np"),
            level::PUBLIC
        )
        .is_err()
    );

    let p1 = card_key("sealed-p1");
    let mut empty_batch = Batch::new();
    assert!(
        seal_word_band(
            &v.snap(),
            &mut empty_batch,
            &p1,
            &stamp(11, "missing"),
            level::PUBLIC
        )
        .is_err()
    );

    let mut lin = Lineage::default();
    lin.written_from.insert(ent_key.clone());
    lin.sources.insert(
        ent_key.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PRIVATE,
        },
    );
    let st_p1 = stamp(12, "p1");
    let mut b1 = Batch::new()
        .put(card_draft(&p1, world("wa"), "approved card"))
        .put(Draft::new(
            lineage_key(&p1),
            KIND_LINEAGE,
            world("wa"),
            bytes(&lin),
        ));
    assert!(
        seal_word_band(&v.snap(), &mut b1, &p1, &st_p1, level::PUBLIC).is_err(),
        "cannot seal below PRIVATE source"
    );
    seal_word_band(&v.snap(), &mut b1, &p1, &st_p1, level::PRIVATE).expect("seals at PRIVATE");

    // Caller batch carrying a Gate word band MUST be rejected by sources_read_as_the_batch_writes.
    assert!(
        sources_read_as_the_batch_writes(&v.snap(), &b1, st_p1.when).is_err(),
        "caller-supplied word band rejected"
    );
    v.apply(b1, &st_p1);

    let view1 = v.pack_view(owner());
    let r1 = view1.get(&p1).unwrap();
    let ws1 = view1.word_sources(&p1, r1.version()).unwrap();
    assert_eq!(ws1.max, level::PRIVATE);
    assert_eq!(shown_level(&ws1, &p1), Some(level::PRIVATE));
    assert_eq!(
        view1
            .shown()
            .iter()
            .find(|s| s.row == shown_id(&p1))
            .map(|s| s.level),
        Some(level::PRIVATE)
    );

    // 3. Copied word band onto another key (same body, same stamp) never lowers below UNSTAMPED.
    let copied_lineage_body = v.snap().get(&lineage_key(&p1)).unwrap().body;
    let p_copy = card_key("copied-key");
    v.apply(
        Batch::new()
            .put(card_draft(&p_copy, world("wa"), "approved card"))
            .put(Draft::new(
                lineage_key(&p_copy),
                KIND_LINEAGE,
                world("wa"),
                copied_lineage_body.clone(),
            )),
        &st_p1,
    );
    let vw_copy = v.pack_view(owner());
    let r_copy = vw_copy.get(&p_copy).unwrap();
    assert_eq!(
        vw_copy.word_sources(&p_copy, r_copy.version()).unwrap().max,
        level::UNSTAMPED,
        "word band bound to another key must not lower band"
    );

    // 4. Word band outliving a rewrite of p1 to a new version never lowers below UNSTAMPED.
    v.apply(
        Batch::new().put(card_draft(&p1, world("wa"), "rewritten without seal")),
        &stamp(30, "rewrite-p1"),
    );
    let vw_rew = v.pack_view(owner());
    let r_rew = vw_rew.get(&p1).unwrap();
    assert_eq!(
        vw_rew.word_sources(&p1, r_rew.version()).unwrap().max,
        level::UNSTAMPED,
        "stale word band from prior version must not lower band"
    );

    // 5. Splicing a valid WordBand tail onto a stripped lineage for the same row fails binding.
    let p_splice = card_key("splice-target");
    let st_sp = stamp(35, "splice");
    let mut b_sp = Batch::new()
        .put(card_draft(&p_splice, world("wa"), "spliced text"))
        .put(Draft::new(
            lineage_key(&p_splice),
            KIND_LINEAGE,
            world("wa"),
            bytes(&lin),
        ));
    seal_word_band(&v.snap(), &mut b_sp, &p_splice, &st_sp, level::PRIVATE).unwrap();
    let sealed_bytes = b_sp
        .wants
        .iter()
        .find_map(|w| match w {
            core_rows::store::Want::Put(d) if d.key == lineage_key(&p_splice) => {
                Some(d.body.clone())
            }
            _ => None,
        })
        .unwrap();
    let tag_pos = sealed_bytes.windows(4).position(|w| w == b"MWB1").unwrap();
    let empty_lin = Lineage::default();
    let mut spliced = bytes(&(
        &empty_lin.written_from,
        &empty_lin.sources,
        &empty_lin.sealed,
        &empty_lin.kept_levels,
    ));
    spliced.extend_from_slice(&sealed_bytes[tag_pos..]);
    v.apply(
        Batch::new()
            .put(card_draft(&p_splice, world("wa"), "spliced text"))
            .put(Draft::new(
                lineage_key(&p_splice),
                KIND_LINEAGE,
                world("wa"),
                spliced,
            )),
        &st_sp,
    );
    let vw_sp = v.pack_view(owner());
    let r_sp = vw_sp.get(&p_splice).unwrap();
    assert!(
        vw_sp.word_sources(&p_splice, r_sp.version()).is_none(),
        "spliced word band with altered lineage on same revision must fail closed"
    );
    assert_eq!(
        vw_sp
            .shown()
            .iter()
            .find(|s| s.row == shown_id(&p_splice))
            .map(|s| s.level),
        Some(level::SEALED),
        "spliced word band on same revision fails closed in shown()"
    );
    assert_eq!(vw_sp.sources(), core_scope::reader::Sources::Unproved);
}

fn test_in_batch_and_transitive_plain_source_capture() {
    let mut v = Vault::new();
    let card_kind = v.tables.kinds.get(&KIND_CARD).unwrap().clone();
    let e_pub = put_entity(&mut v, "pub-root", world("wa"), level::PUBLIC, 10);

    // Way 1 (in-batch 3-hop chain A -> B -> C): build batch with put_table_row_in_batch,
    // verify caller batch check passes before sealing, then Gate seals A, B, C in order.
    let (a, b, c) = (
        card_key("chain-a"),
        card_key("chain-b"),
        card_key("chain-c"),
    );
    let st = stamp(20, "in-batch-chain");
    let snap = v.snap();
    let shown = |k: &RowKey| snap.get(k).is_some();
    let mut batch = put_table_row_in_batch(
        &snap,
        SideRows(&snap),
        &shown,
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(20),
        card_draft(&a, world("wa"), "a"),
        std::slice::from_ref(&e_pub),
        &Batch::new(),
    )
    .expect("put a");
    let b_part = put_table_row_in_batch(
        &snap,
        SideRows(&snap),
        &shown,
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(20),
        card_draft(&b, world("wa"), "b"),
        std::slice::from_ref(&a),
        &batch,
    )
    .expect("put b from a in batch");
    batch = batch.and(b_part);
    let c_part = put_table_row_in_batch(
        &snap,
        SideRows(&snap),
        &shown,
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(20),
        card_draft(&c, world("wa"), "c"),
        std::slice::from_ref(&b),
        &batch,
    )
    .expect("put c from b in batch");
    batch = batch.and(c_part);

    sources_read_as_the_batch_writes(&snap, &batch, st.when).expect("clean caller batch passes");
    seal_word_band(&snap, &mut batch, &a, &st, level::PUBLIC).expect("seal a");
    seal_word_band(&snap, &mut batch, &b, &st, level::PRIVATE).expect("seal b");
    assert!(
        seal_word_band(&snap, &mut batch, &c, &st, level::PUBLIC).is_err(),
        "cannot seal c below b's PRIVATE band"
    );
    seal_word_band(&snap, &mut batch, &c, &st, level::PRIVATE).expect("seal c");
    v.apply(batch, &st);

    // Cross-commit transitive derivation D from standing C via put_table_row_in_batch.
    let d = card_key("chain-d");
    let st_d = stamp(30, "standing-d");
    let view_d = v.pack_view(owner());
    let snap_d = v.snap();
    let shown_d = |k: &RowKey| view_d.get(k).is_some();
    let mut batch_d = put_table_row_in_batch(
        &view_d,
        SideRows(&snap_d),
        &shown_d,
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(30),
        card_draft(&d, world("wa"), "d"),
        std::slice::from_ref(&c),
        &Batch::new(),
    )
    .expect("put d from standing sealed c through narrowed view");
    assert!(seal_word_band(&snap_d, &mut batch_d, &d, &st_d, level::PUBLIC).is_err());
    seal_word_band(&snap_d, &mut batch_d, &d, &st_d, level::PRIVATE).expect("seal d at PRIVATE");
    v.apply(batch_d, &st_d);

    let vw = v.pack_view(owner());
    let r_d = vw.get(&d).unwrap();
    let ws_d = vw.word_sources(&d, r_d.version()).expect("d group proved");
    assert_eq!(ws_d.max, level::PRIVATE);
    assert_eq!(shown_level(&ws_d, &d), Some(level::PRIVATE));
    assert_eq!(shown_level(&ws_d, &c), Some(level::PRIVATE));
    assert_eq!(shown_level(&ws_d, &b), Some(level::PRIVATE));
    assert_eq!(shown_level(&ws_d, &a), Some(level::PUBLIC));
    assert_eq!(shown_level(&ws_d, &e_pub), Some(level::PUBLIC));

    // Way 2 (seal upstream in batch before put_table_row_in_batch).
    let (x, y) = (card_key("w2-x"), card_key("w2-y"));
    let st2 = stamp(40, "way2");
    let snap2 = v.snap();
    let mut b2 = Batch::new().put(card_draft(&x, world("wa"), "x"));
    seal_word_band(&snap2, &mut b2, &x, &st2, level::PUBLIC).expect("seal x first");
    let y_part = put_table_row_in_batch(
        &snap2,
        SideRows(&snap2),
        &|k| snap2.get(k).is_some(),
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(40),
        card_draft(&y, world("wa"), "y"),
        std::slice::from_ref(&x),
        &b2,
    )
    .expect("put y from already-sealed x in batch");
    b2 = b2.and(y_part);
    seal_word_band(&snap2, &mut b2, &y, &st2, level::PUBLIC).expect("seal y at PUBLIC");
    v.apply(b2, &st2);
    let vw2 = v.pack_view(owner());
    let r_y = vw2.get(&y).unwrap();
    assert_eq!(
        vw2.word_sources(&y, r_y.version()).unwrap().max,
        level::PUBLIC
    );

    // Older reading preservation: unstamped u1 -> u2 captures UNSTAMPED floor; rewriting u1 sealed
    // at PUBLIC and u2 from u1 must NOT lower u2's older UNSTAMPED reading of u1.
    let (u1, u2) = (card_key("old-u1"), card_key("old-u2"));
    let st_u1 = stamp(50, "u1-unstamped");
    v.apply(Batch::new().put(card_draft(&u1, world("wa"), "u1")), &st_u1);
    let snap_u1 = v.snap();
    let u2_b1 = put_table_row_in_batch(
        &snap_u1,
        SideRows(&snap_u1),
        &|k| snap_u1.get(k).is_some(),
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(51),
        card_draft(&u2, world("wa"), "u2-v1"),
        std::slice::from_ref(&u1),
        &Batch::new(),
    )
    .expect("u2 from unstamped u1");
    v.apply(u2_b1, &stamp(51, "u2-v1"));

    let snap_u2 = v.snap();
    let st_u2 = stamp(52, "u1-sealed-u2-rewritten");
    let mut rewrite_batch = Batch::new().put(card_draft(&u1, world("wa"), "u1-v2"));
    let u2_b2 = put_table_row_in_batch(
        &snap_u2,
        SideRows(&snap_u2),
        &|k| snap_u2.get(k).is_some(),
        &|_| true,
        &own_kind,
        &card_kind,
        &cx(52),
        card_draft(&u2, world("wa"), "u2-v2"),
        std::slice::from_ref(&u1),
        &rewrite_batch,
    )
    .expect("u2 rewritten from u1 in batch");
    rewrite_batch = rewrite_batch.and(u2_b2);
    seal_word_band(&snap_u2, &mut rewrite_batch, &u1, &st_u2, level::PUBLIC).expect("seal u1");
    assert!(
        seal_word_band(&snap_u2, &mut rewrite_batch, &u2, &st_u2, level::PUBLIC).is_err(),
        "older UNSTAMPED reading of u1 on u2 must not be lowered"
    );
    seal_word_band(&snap_u2, &mut rewrite_batch, &u2, &st_u2, level::UNSTAMPED)
        .expect("seals at UNSTAMPED floor");
    v.apply(rewrite_batch, &st_u2);
}

fn test_old_positional_lineage_kept_levels_and_malformed_tails() {
    let mut v = Vault::new();
    let src = put_entity(&mut v, "old-src", world("wa"), level::PRIVATE, 10);
    let mut wf = BTreeSet::new();
    wf.insert(src.clone());
    let mut srcs = BTreeMap::new();
    srcs.insert(
        src.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PRIVATE,
        },
    );
    let sealed: Option<SealCause> = None;

    // Old 3-field positional lineage.
    let k3 = card_key("old-3");
    let old3 = bytes(&(&wf, &srcs, &sealed));
    v.apply(
        Batch::new()
            .put(card_draft(&k3, world("wa"), "old 3"))
            .put(Draft::new(
                lineage_key(&k3),
                KIND_LINEAGE,
                world("wa"),
                old3.clone(),
            )),
        &stamp(15, "old3"),
    );
    assert!(lineage_of(&v.snap(), &k3).is_some());
    let vw3 = v.pack_view(owner());
    let r3 = vw3.get(&k3).unwrap();
    let ws3 = vw3
        .word_sources(&k3, r3.version())
        .expect("old 3-field decodes");
    assert_eq!(ws3.max, level::UNSTAMPED);
    assert_eq!(shown_level(&ws3, &src), Some(level::PRIVATE));

    // Old 4-field positional lineage with kept_levels.
    let k4 = card_key("old-4");
    let kept: BTreeMap<RowKey, u8> = BTreeMap::from([(src.clone(), level::RESTRICTED)]);
    let old4 = bytes(&(&wf, &srcs, &sealed, &kept));
    v.apply(
        Batch::new()
            .put(card_draft(&k4, world("wa"), "old 4"))
            .put(Draft::new(
                lineage_key(&k4),
                KIND_LINEAGE,
                world("wa"),
                old4.clone(),
            )),
        &stamp(16, "old4"),
    );
    let decoded4 = lineage_of(&v.snap(), &k4).expect("old 4-field decodes");
    assert_eq!(decoded4.kept_levels, kept);
    let vw4 = v.pack_view(owner());
    let r4 = vw4.get(&k4).unwrap();
    let ws4 = vw4
        .word_sources(&k4, r4.version())
        .expect("old 4-field proved");
    assert_eq!(ws4.max, level::RESTRICTED, "kept_levels floor respected");

    // Malformed trailing bytes after old 4-field and truncated extensions cannot look absent.
    let k_bad_tail = card_key("bad-tail");
    let mut bad_tail = old4.clone();
    bad_tail.extend_from_slice(b"BAD!");
    v.apply(
        Batch::new()
            .put(card_draft(&k_bad_tail, world("wa"), "bad tail"))
            .put(Draft::new(
                lineage_key(&k_bad_tail),
                KIND_LINEAGE,
                world("wa"),
                bad_tail,
            )),
        &stamp(17, "bad-tail"),
    );
    assert!(lineage_of(&v.snap(), &k_bad_tail).is_none());
    let vw_bad = v.pack_view(owner());
    let r_bad = vw_bad.get(&k_bad_tail).unwrap();
    assert!(vw_bad.word_sources(&k_bad_tail, r_bad.version()).is_none());
    assert_eq!(vw_bad.sources(), Sources::Unproved);

    // Truncate an actual sealed word-band lineage by 3 bytes.
    let k_trunc = card_key("trunc-wb");
    let st_t = stamp(18, "trunc");
    let mut bt = Batch::new().put(card_draft(&k_trunc, world("wa"), "trunc"));
    seal_word_band(&v.snap(), &mut bt, &k_trunc, &st_t, level::PUBLIC).unwrap();
    let mut wb_bytes = bt
        .wants
        .iter()
        .find_map(|w| match w {
            core_rows::store::Want::Put(d) if d.key == lineage_key(&k_trunc) => {
                Some(d.body.clone())
            }
            _ => None,
        })
        .unwrap();
    wb_bytes.truncate(wb_bytes.len() - 3);
    v.apply(
        Batch::new()
            .put(card_draft(&k_trunc, world("wa"), "trunc"))
            .put(Draft::new(
                lineage_key(&k_trunc),
                KIND_LINEAGE,
                world("wa"),
                wb_bytes,
            )),
        &st_t,
    );
    assert!(lineage_of(&v.snap(), &k_trunc).is_none());
    let vw_tr = v.pack_view(owner());
    let r_tr = vw_tr.get(&k_trunc).unwrap();
    assert!(vw_tr.word_sources(&k_trunc, r_tr.version()).is_none());
    assert_eq!(vw_tr.sources(), Sources::Unproved);
}

fn test_erase_reader_restrictions_replica_carry_and_reopen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file_key = Arc::new(FileKey::generate());
    let tbl = tables();

    let (e_key, p_key, ruled_key, st_seal) = {
        let (store, mut write) =
            Store::open(dir.path(), file_key.clone(), "persist").expect("open");
        write.set_kinds(&tbl.kinds).expect("kinds");
        let eid = entity_id(&KIND_PAGE, b"persist-src");
        let mut e_body = EntityBody::new(KIND_PAGE, "persist-src");
        e_body.level = level::PUBLIC;
        let e_key = entity_key(eid);
        write
            .apply(Change::from_batch(
                Batch::new()
                    .put(storage_id_draft(id("copy-origin"), world("wa")))
                    .put(entity_draft(eid, world("wa"), &e_body)),
                &stamp(10, "init"),
            ))
            .expect("init");

        let p_key = card_key("persist-card");
        let card_kind = tbl.kinds.get(&KIND_CARD).unwrap().clone();
        let snap = store.snapshot();
        let mut batch = put_table_row_in_batch(
            &snap,
            SideRows(&snap),
            &|k| snap.get(k).is_some(),
            &|_| true,
            &own_kind,
            &card_kind,
            &cx(20),
            card_draft(&p_key, world("wa"), "carried and reopened"),
            std::slice::from_ref(&e_key),
            &Batch::new(),
        )
        .expect("put card");
        let st_seal = stamp(20, "seal-persist");
        seal_word_band(&snap, &mut batch, &p_key, &st_seal, level::PUBLIC).expect("seal");

        // Also seal a ruled plain row (ReaderRule::AnyoneInThePlace) at PUBLIC: existing reader
        // restriction (UNSTAMPED floor) must remain intact for readers below UNSTAMPED.
        let ruled_key = RowKey::by_id(TABLE_RULED_CARD, id("ruled-pub"));
        let ruled_draft = Draft::of(ruled_key.clone(), KIND_RULED_CARD, world("wa"), &"ruled");
        batch = batch.put(ruled_draft);
        seal_word_band(&snap, &mut batch, &ruled_key, &st_seal, level::PUBLIC).expect("seal ruled");
        write
            .apply(Change::from_batch(batch, &st_seal))
            .expect("commit");

        // Erase statement reaches the sealed plain row via its lineage.
        let stmt = erase_statement(&store.snapshot(), &e_key);
        assert!(
            stmt.keys().contains(&p_key),
            "erase reaches sealed plain row"
        );

        // Existing reader restriction preserved on ruled plain row.
        let rs = ReadState {
            snapshot: store.snapshot(),
            folded: Folded::empty(),
            tables: tbl.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy-origin"),
                joined: true,
            },
            machine: id("machine-a"),
            times: Times {
                recording: Moment(1000),
                authority: Moment(1000),
            },
        };
        let low_reader = NarrowedView::new(
            &rs,
            BodyOf::Pack(PACK),
            reader_with_floor("mira", world("wa"), level::PRIVATE),
            Vec::new(),
        );
        assert!(
            low_reader.get(&ruled_key).is_none(),
            "word band must not weaken existing plain-row reader restriction below UNSTAMPED"
        );
        let ok_reader = NarrowedView::new(
            &rs,
            BodyOf::Pack(PACK),
            reader_with_floor("otto", world("wa"), level::UNSTAMPED),
            Vec::new(),
        );
        let served_ruled = ok_reader
            .get(&ruled_key)
            .expect("UNSTAMPED reader admitted");
        assert_eq!(
            ok_reader
                .word_sources(&ruled_key, served_ruled.version())
                .unwrap()
                .max,
            level::PUBLIC
        );

        // Replica carry to an empty peer store preserves the exact word-band lineage bytes.
        let mut ks = Keystore::in_memory();
        let origin_h = ks.generate();
        let origin_pub = ks.public(&origin_h).expect("origin pub");
        let peer_h = ks.generate();
        let peer_pub = ks.public(&peer_h).expect("peer pub");
        let origin_id = MachineId(id("machine-a"));
        let peer_id = MachineId(id("machine-peer"));
        let mut machines = MachinePart::default();
        machines.admit(MachineRecord {
            id: origin_id,
            key: origin_pub,
            class: MachineClass::Yours,
            residence: Residence(5),
            standing: MachineStanding::In,
        });
        machines.admit(MachineRecord {
            id: peer_id,
            key: peer_pub,
            class: MachineClass::Yours,
            residence: Residence(5),
            standing: MachineStanding::In,
        });
        let peer_wants = PeerWants {
            machine: peer_id,
            carriage: Carriage::whole_vault(),
            level: SyncLevel::FullCopy,
            follows: BTreeSet::new(),
            since: None,
            predicted: BTreeSet::new(),
        };
        let unit = row_unit_for_peer(&store.snapshot(), &machines, &peer_wants, None, &p_key)
            .expect("peer receives unit");
        let wire = encode(&unit);
        let decoded = decode(&wire).expect("decode unit");

        let (peer_store, mut peer_write) = Store::open_in_memory();
        peer_write.set_kinds(&tbl.kinds).expect("peer kinds");
        let peer_snap = peer_store.snapshot();
        let empty_hold = BTreeSet::new();
        let empty_removed = BTreeMap::new();
        let empty_pins = BTreeMap::new();
        let whole = Carriage::whole_vault();
        let taken = receive(
            &peer_snap,
            &decoded,
            &Handed {
                this: peer_id,
                from: origin_id,
                machines: &machines,
                this_carries: &whole,
                sender_carries: &whole,
                kinds: &tbl.kinds,
                under_hold: &empty_hold,
                protected: &[],
                removed_through: &empty_removed,
                pins: &empty_pins,
                proves: |_, _, _| false,
                catalogue_table: None,
                at: Moment(25),
            },
        )
        .expect("peer receives");
        peer_write
            .apply(taken.into_change(&stamp(25, "peer-land")))
            .expect("peer applies");
        let peer_rs = ReadState {
            snapshot: peer_store.snapshot(),
            folded: Folded::empty(),
            tables: tbl.clone(),
            verbs: Arc::new(VerbTable::default()),
            copy: CopyState {
                storage: id("copy-peer"),
                joined: true,
            },
            machine: id("machine-peer"),
            times: Times {
                recording: Moment(1000),
                authority: Moment(1000),
            },
        };
        let peer_view = NarrowedView::new(&peer_rs, BodyOf::Pack(PACK), owner(), Vec::new());
        let peer_row = peer_view
            .get(&p_key)
            .expect("peer serves carried plain row");
        let peer_ws = peer_view
            .word_sources(&p_key, peer_row.version())
            .expect("peer proves carried word band");
        assert_eq!(
            peer_ws.max,
            level::PUBLIC,
            "word band survives replica carry"
        );
        assert_eq!(
            peer_view
                .shown()
                .iter()
                .find(|s: &&Shown| s.row == shown_id(&p_key))
                .map(|s| s.level),
            Some(level::PUBLIC)
        );
        (e_key, p_key, ruled_key, st_seal)
    };

    // Reopen persistent Store and verify the word band survives restart intact.
    let (reopened, mut reopen_write) =
        Store::open(dir.path(), file_key, "persist").expect("reopen");
    reopen_write.set_kinds(&tbl.kinds).expect("kinds");
    let rs = ReadState {
        snapshot: reopened.snapshot(),
        folded: Folded::empty(),
        tables: tbl,
        verbs: Arc::new(VerbTable::default()),
        copy: CopyState {
            storage: id("copy-origin"),
            joined: true,
        },
        machine: id("machine-a"),
        times: Times {
            recording: Moment(1000),
            authority: Moment(1000),
        },
    };
    let view = NarrowedView::new(&rs, BodyOf::Pack(PACK), owner(), Vec::new());
    let row = view.get(&p_key).expect("reopened plain row served");
    assert_eq!(row.stamp, st_seal);
    let ws = view
        .word_sources(&p_key, row.version())
        .expect("reopened group proved");
    assert_eq!(ws.max, level::PUBLIC, "word band survives Store reopen");
    assert_eq!(shown_level(&ws, &e_key), Some(level::PUBLIC));
    assert_eq!(shown_level(&ws, &p_key), Some(level::PUBLIC));
    assert!(view.get(&ruled_key).is_some());
}

fn test_inner_commit_lineage_seals_tampering_and_edge_cases() {
    let mut v = Vault::new();
    let e_pub = put_entity(&mut v, "ic-pub", world("wa"), level::PUBLIC, 10);
    let p = card_key("ic-card");
    let mut lin = Lineage::default();
    lin.written_from.insert(e_pub.clone());
    lin.sources.insert(
        e_pub.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(10),
            level: level::PUBLIC,
        },
    );
    let st_p = stamp(20, "ic-card");
    let mut b = Batch::new()
        .put(card_draft(&p, world("wa"), "inner-commit card"))
        .put(Draft::new(
            lineage_key(&p),
            KIND_LINEAGE,
            world("wa"),
            bytes(&lin),
        ));
    // Invalid band outside stored domain must be refused.
    assert!(seal_word_band(&v.snap(), &mut b, &p, &st_p, 4).is_err());
    assert!(seal_word_band(&v.snap(), &mut b, &p, &st_p, 100).is_err());
    seal_word_band(&v.snap(), &mut b, &p, &st_p, level::PUBLIC).expect("valid seal");
    assert!(
        b.expects.is_empty(),
        "seal_word_band must not inject unsolicited expectations"
    );
    v.apply(b, &st_p);

    // Serve p at v1 from S0.
    let vw = v.pack_view(owner());
    let r_v1 = vw.get(&p).expect("serves v1");
    let v1 = r_v1.version();
    assert_eq!(vw.word_sources(&p, v1).unwrap().max, level::PUBLIC);

    // Inner commit S1: seal lineage_key(&p) with SourceRedacted while p stays at v1.
    let mut lin_red = lin.clone();
    lin_red.sealed = Some(SealCause::SourceRedacted);
    v.apply(
        Batch::new().put(Draft::new(
            lineage_key(&p),
            KIND_LINEAGE,
            world("wa"),
            bytes(&lin_red),
        )),
        &stamp(25, "ic-red"),
    );
    vw.see_own_inner_commit(v.snap());
    let ws_red = vw
        .word_sources(&p, v1)
        .expect("SourceRedacted is still proved at SEALED");
    assert_eq!(ws_red.max, level::SEALED);
    assert_eq!(shown_level(&ws_red, &p), Some(level::SEALED));

    // Inner commit S2: seal lineage_key(&p) with SourceErased while p stays at v1.
    let mut lin_er = lin.clone();
    lin_er.sealed = Some(SealCause::SourceErased);
    v.apply(
        Batch::new().put(Draft::new(
            lineage_key(&p),
            KIND_LINEAGE,
            world("wa"),
            bytes(&lin_er),
        )),
        &stamp(30, "ic-erased"),
    );
    vw.see_own_inner_commit(v.snap());
    assert!(
        vw.word_sources(&p, v1).is_none(),
        "live SourceErased on same revision invalidates word_sources"
    );
    assert_eq!(vw.sources(), core_scope::reader::Sources::Unproved);

    // Byte-flip tampering of wb.band (RESTRICTED -> PUBLIC) on same revision must fail closed,
    // never downgrading RESTRICTED -> UNSTAMPED.
    let p_flip = card_key("band-flip");
    let st_flip = stamp(40, "band-flip");
    let mut b_flip = Batch::new().put(card_draft(&p_flip, world("wa"), "restricted text"));
    seal_word_band(&v.snap(), &mut b_flip, &p_flip, &st_flip, level::RESTRICTED)
        .expect("seal RESTRICTED");
    let mut raw_bytes = b_flip
        .wants
        .iter()
        .find_map(|w| match w {
            core_rows::store::Want::Put(d) if d.key == lineage_key(&p_flip) => Some(d.body.clone()),
            _ => None,
        })
        .unwrap();
    let tag_pos = raw_bytes.windows(4).position(|w| w == b"MWB1").unwrap();
    assert_eq!(raw_bytes[tag_pos + 4], level::RESTRICTED);
    raw_bytes[tag_pos + 4] = level::PUBLIC;
    v.apply(
        Batch::new()
            .put(card_draft(&p_flip, world("wa"), "restricted text"))
            .put(Draft::new(
                lineage_key(&p_flip),
                KIND_LINEAGE,
                world("wa"),
                raw_bytes,
            )),
        &st_flip,
    );
    let vw_flip = v.pack_view(owner());
    let r_flip = vw_flip.get(&p_flip).unwrap();
    assert!(
        vw_flip.word_sources(&p_flip, r_flip.version()).is_none(),
        "bit-flipped WordBand band byte on same revision must fail closed"
    );
    assert_eq!(
        vw_flip
            .shown()
            .iter()
            .find(|s| s.row == shown_id(&p_flip))
            .map(|s| s.level),
        Some(level::SEALED)
    );

    // Copied WordBand onto a different key with IDENTICAL body and stamp must NOT lower band.
    let p_orig = card_key("same-body-orig");
    let p_copy = card_key("same-body-copy");
    let st_same = stamp(50, "same-body");
    let mut b_orig = Batch::new().put(card_draft(&p_orig, world("wa"), "identical text"));
    seal_word_band(&v.snap(), &mut b_orig, &p_orig, &st_same, level::PUBLIC).unwrap();
    let orig_bytes = b_orig
        .wants
        .iter()
        .find_map(|w| match w {
            core_rows::store::Want::Put(d) if d.key == lineage_key(&p_orig) => Some(d.body.clone()),
            _ => None,
        })
        .unwrap();
    v.apply(b_orig, &st_same);
    v.apply(
        Batch::new()
            .put(card_draft(&p_copy, world("wa"), "identical text"))
            .put(Draft::new(
                lineage_key(&p_copy),
                KIND_LINEAGE,
                world("wa"),
                orig_bytes,
            )),
        &st_same,
    );
    let vw_same = v.pack_view(owner());
    let r_orig = vw_same.get(&p_orig).unwrap();
    let r_copy = vw_same.get(&p_copy).unwrap();
    assert_eq!(
        vw_same.word_sources(&p_orig, r_orig.version()).unwrap().max,
        level::PUBLIC
    );
    assert_eq!(
        vw_same.word_sources(&p_copy, r_copy.version()).unwrap().max,
        level::UNSTAMPED,
        "copied WordBand on another key with identical body/stamp must stay UNSTAMPED"
    );

    // Orphan kept_levels entry not present in sources must fail closed.
    let p_orphan = card_key("orphan-kept");
    let mut orphan_lin = Lineage::default();
    orphan_lin
        .kept_levels
        .insert(e_pub.clone(), level::RESTRICTED);
    let orphan_bytes = bytes(&(
        &orphan_lin.written_from,
        &orphan_lin.sources,
        &orphan_lin.sealed,
        &orphan_lin.kept_levels,
    ));
    let st_orp = stamp(60, "orphan-kept");
    let mut b_orp = Batch::new()
        .put(card_draft(&p_orphan, world("wa"), "orphan kept"))
        .put(Draft::new(
            lineage_key(&p_orphan),
            KIND_LINEAGE,
            world("wa"),
            orphan_bytes,
        ));
    assert!(seal_word_band(&v.snap(), &mut b_orp, &p_orphan, &st_orp, level::RESTRICTED).is_err());
    v.apply(b_orp, &st_orp);
    let vw_orp = v.pack_view(owner());
    let r_orp = vw_orp.get(&p_orphan).unwrap();
    assert!(
        vw_orp.word_sources(&p_orphan, r_orp.version()).is_none(),
        "orphan kept_levels entry without source mark must fail closed"
    );

    // Absent source whose standing lineage_key is unreadable must fail closed.
    let gone_src = card_key("gone-src");
    let p_from_gone = card_key("from-gone-src");
    let mut lin_gone = Lineage::default();
    lin_gone.written_from.insert(gone_src.clone());
    lin_gone.sources.insert(
        gone_src.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(5),
            level: level::PUBLIC,
        },
    );
    v.apply(
        Batch::new()
            .put(Draft::new(
                lineage_key(&gone_src),
                KIND_LINEAGE,
                world("wa"),
                b"corrupt-lineage".to_vec(),
            ))
            .put(card_draft(&p_from_gone, world("wa"), "derived"))
            .put(Draft::new(
                lineage_key(&p_from_gone),
                KIND_LINEAGE,
                world("wa"),
                bytes(&lin_gone),
            )),
        &stamp(70, "gone-src-corrupt"),
    );
    let vw_gone = v.pack_view(owner());
    let r_gone = vw_gone.get(&p_from_gone).unwrap();
    assert!(
        vw_gone
            .word_sources(&p_from_gone, r_gone.version())
            .is_none(),
        "absent source with unreadable lineage_key must fail closed"
    );
}

fn test_extension_integrity_document_checks_and_in_batch_standing_marks() {
    let mut v = Vault::new();
    let e_pub = put_entity(&mut v, "ext-pub", world("wa"), level::PUBLIC, 10);
    let ckind = KindDecl::new(KIND_CARD, TABLE_CARD, Shape::Table);
    let human_at = |t: u64| WriteContext {
        writer: Writer {
            id: id("owner"),
            class: WriterClass::Human,
        },
        at: Moment(t),
    };

    // 1. Flipping ANY byte of a Gate-sealed lineage row must fail decode cleanly (never look absent).
    let p_seal = card_key("ext-sealed");
    let st_s = stamp(20, "ext-seal");
    let mut b_s = put_table_row_in_batch(
        &v.snap(),
        SideRows(&v.snap()),
        &|_| true,
        &|_| true,
        &own_kind,
        &ckind,
        &human_at(20),
        card_draft(&p_seal, world("wa"), "sealed"),
        std::slice::from_ref(&e_pub),
        &Batch::new(),
    )
    .expect("put card");
    seal_word_band(&v.snap(), &mut b_s, &p_seal, &st_s, level::PUBLIC).expect("seal");
    v.apply(b_s, &st_s);

    let sealed_lrow = v
        .snap()
        .get(&lineage_key(&p_seal))
        .expect("sealed lineage row");
    // Check a spread of offsets across base, tag, band, key_hash, version, stamp, binding, ext_check.
    let len = sealed_lrow.body.len();
    let mut offsets: Vec<usize> = (0..len).step_by(7).collect();
    offsets.push(len - 1);
    offsets.push(len - 33);
    for idx in offsets {
        let mut flipped = sealed_lrow.body.clone();
        flipped[idx] ^= 0x01;
        let p_bad = card_key(&format!("ext-flip-{idx}"));
        let st_bad = stamp(30 + idx as u64, &format!("flip-{idx}"));
        v.apply(
            Batch::new()
                .put(card_draft(&p_bad, world("wa"), "sealed"))
                .put(Draft::new(
                    lineage_key(&p_bad),
                    KIND_LINEAGE,
                    world("wa"),
                    flipped,
                )),
            &st_bad,
        );
        assert!(
            lineage_of(&v.snap(), &p_bad).is_none(),
            "flipped byte at {idx} must make lineage unreadable, not absent"
        );
        let vw = v.pack_view(owner());
        let r = vw.get(&p_bad).unwrap();
        assert!(
            vw.word_sources(&p_bad, r.version()).is_none(),
            "flipped byte at {idx} must make word_sources None"
        );
        assert_eq!(vw.sources(), Sources::Unproved);
        assert_eq!(
            vw.shown()
                .iter()
                .find(|s| s.row == shown_id(&p_bad))
                .map(|s| s.level),
            Some(level::SEALED),
            "flipped byte at {idx} must report SEALED in shown(), never UNSTAMPED"
        );
    }

    // 2. Redacted entity with DocumentEdit raises both entity and edit to SEALED.
    let red_eid = entity_id(&KIND_PAGE, b"redacted-doc-owner");
    let red_ekey = entity_key(red_eid);
    let mut red_body = EntityBody::new(KIND_PAGE, "redacted-doc-owner");
    red_body.level = level::PUBLIC;
    let red_dkey = document_key(red_eid, 1, id("owner"));
    let red_edit = DocumentEdit {
        entity: red_eid,
        offset: 0,
        remove: 0,
        insert: "secret text".into(),
        writer: Writer {
            id: id("owner"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        follows: None,
    };
    v.apply(
        Batch::new()
            .put(entity_draft(red_eid, world("wa"), &red_body))
            .put(Draft::of(
                red_dkey.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &red_edit,
            ))
            .put(Draft::new(
                mark_key_of(&red_ekey),
                KIND_REDACTION_MARK,
                world("wa"),
                bytes(&Mark::Redacted { at: Moment(40) }),
            )),
        &stamp(40, "redacted-entity-doc"),
    );
    let vw_red = v.core_view(owner());
    let re = vw_red.get(&red_ekey).unwrap();
    let ws_red = vw_red
        .word_sources(&red_ekey, re.version())
        .expect("redacted entity with edit is proved SEALED");
    assert_eq!(ws_red.max, level::SEALED);
    assert_eq!(shown_level(&ws_red, &red_ekey), Some(level::SEALED));
    assert_eq!(shown_level(&ws_red, &red_dkey), Some(level::SEALED));

    // 3. Mismatched DocumentEdit.entity != key entity fails closed.
    let e_a = entity_id(&KIND_PAGE, b"doc-mismatch-a");
    let e_b = entity_id(&KIND_PAGE, b"doc-mismatch-b");
    let e_a_key = entity_key(e_a);
    let mut body_a = EntityBody::new(KIND_PAGE, "doc-mismatch-a");
    body_a.level = level::PUBLIC;
    let bad_dkey = document_key(e_a, 1, id("owner"));
    let bad_edit = DocumentEdit {
        entity: e_b,
        offset: 0,
        remove: 0,
        insert: "wrong owner".into(),
        writer: Writer {
            id: id("owner"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        follows: None,
    };
    v.apply(
        Batch::new()
            .put(entity_draft(e_a, world("wa"), &body_a))
            .put(Draft::of(
                bad_dkey.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &bad_edit,
            )),
        &stamp(50, "mismatch-edit"),
    );
    let vw_mm = v.core_view(owner());
    let ra = vw_mm.get(&e_a_key).unwrap();
    let rd = vw_mm.get(&bad_dkey).unwrap();
    assert!(vw_mm.word_sources(&e_a_key, ra.version()).is_none());
    assert!(vw_mm.word_sources(&bad_dkey, rd.version()).is_none());

    // 4. Absent TABLE_DOCUMENT source still checks its owner entity's live level and marks.
    let e_doc_own = entity_id(&KIND_PAGE, b"absent-doc-owner");
    let e_doc_own_key = entity_key(e_doc_own);
    let mut own_body = EntityBody::new(KIND_PAGE, "absent-doc-owner");
    own_body.level = level::RESTRICTED;
    let gone_doc_key = document_key(e_doc_own, 1, id("owner"));
    let p_from_gone_doc = card_key("from-gone-doc");
    let mut lin_doc = Lineage::default();
    lin_doc.written_from.insert(gone_doc_key.clone());
    lin_doc.sources.insert(
        gone_doc_key.clone(),
        SourceMark::Seen {
            place: world("wa"),
            written: Moment(5),
            level: level::PUBLIC,
        },
    );
    v.apply(
        Batch::new()
            .put(entity_draft(e_doc_own, world("wa"), &own_body))
            .put(card_draft(&p_from_gone_doc, world("wa"), "from gone doc"))
            .put(Draft::new(
                lineage_key(&p_from_gone_doc),
                KIND_LINEAGE,
                world("wa"),
                bytes(&lin_doc),
            )),
        &stamp(60, "absent-doc-src"),
    );
    let vw_ad = v.pack_view(owner());
    let rad = vw_ad.get(&p_from_gone_doc).unwrap();
    let ws_ad = vw_ad
        .word_sources(&p_from_gone_doc, rad.version())
        .expect("absent doc source resolves owner");
    assert_eq!(ws_ad.max, level::RESTRICTED);
    assert_eq!(shown_level(&ws_ad, &e_doc_own_key), Some(level::RESTRICTED));

    // Erasing that owner makes word_sources None.
    v.apply(
        Batch::new().put(Draft::new(
            mark_key_of(&e_doc_own_key),
            KIND_ERASE_MARK,
            world("wa"),
            bytes(&Mark::Erased {
                at: Moment(65),
                case: e_doc_own_key.clone(),
                stage: PresenceState::ErasedSweepOwed,
                detail: None,
                kind: None,
            }),
        )),
        &stamp(65, "erase-absent-doc-owner"),
    );
    vw_ad.see_own_inner_commit(v.snap());
    assert!(
        vw_ad
            .word_sources(&p_from_gone_doc, rad.version())
            .is_none(),
        "erased owner of absent doc source must fail closed"
    );

    // 5. In-batch plain overwrite without putting lineage_key still respects standing marks.
    let p_marked = card_key("standing-redacted-plain");
    v.apply(
        Batch::new()
            .put(card_draft(&p_marked, world("wa"), "v1"))
            .put(Draft::new(
                mark_key_of(&p_marked),
                KIND_REDACTION_MARK,
                world("wa"),
                bytes(&Mark::Redacted { at: Moment(70) }),
            )),
        &stamp(70, "standing-redacted"),
    );
    let b_over = Batch::new().put(card_draft(&p_marked, world("wa"), "v2"));
    let p_dep = card_key("dep-on-redacted-in-batch");
    let b_dep = put_table_row_in_batch(
        &v.snap(),
        SideRows(&v.snap()),
        &|_| true,
        &|_| true,
        &own_kind,
        &ckind,
        &human_at(75),
        card_draft(&p_dep, world("wa"), "dep"),
        std::slice::from_ref(&p_marked),
        &b_over,
    )
    .expect("dep batch");
    let st_dep = stamp(75, "dep-over-redacted");
    v.apply(b_over.and(b_dep), &st_dep);
    let dep_lin = lineage_of(&v.snap(), &p_dep).expect("dep lineage");
    assert_eq!(dep_lin.sealed, Some(SealCause::SourceRedacted));
    match dep_lin.sources.get(&p_marked) {
        Some(SourceMark::Seen { level, .. }) => assert_eq!(*level, level::SEALED),
        other => panic!("expected SEALED mark, got {other:?}"),
    }
}

fn test_dag_cycles_transitive_unstamped_and_doc_owner_hardening() {
    let mut v = Vault::new();

    // 1. Valid Entity <-> Document DAG: P depends on E, D1 (edit of E) depends on P.
    let e_id = entity_id(&KIND_PAGE, b"dag-entity");
    let e_key = entity_key(e_id);
    let mut e_body = EntityBody::new(KIND_PAGE.clone(), "dag");
    e_body.level = level::PUBLIC;
    v.apply(
        Batch::new().put(entity_draft(e_id, world("wa"), &e_body)),
        &stamp(10, "dag-e"),
    );
    let p_key = card_key("dag-p");
    let p_lin = Lineage {
        written_from: BTreeSet::from([e_key.clone()]),
        sources: BTreeMap::from([(
            e_key.clone(),
            SourceMark::Seen {
                place: world("wa"),
                written: Moment(10),
                level: level::PUBLIC,
            },
        )]),
        ..Lineage::default()
    };
    let mut b_p = Batch::new()
        .put(card_draft(&p_key, world("wa"), "from-e"))
        .put(Draft::new(
            lineage_key(&p_key),
            KIND_LINEAGE,
            world("wa"),
            bytes(&p_lin),
        ));
    let st_p = stamp(15, "dag-p");
    seal_word_band(&v.snap(), &mut b_p, &p_key, &st_p, level::PUBLIC)
        .expect("seal p from public e");
    v.apply(b_p, &st_p);

    // Add document edit D1 of E that cites P in its lineage (valid DAG: D1 -> P -> E).
    let d1_key = document_key(e_id, 1, id("writer"));
    let d1_edit = DocumentEdit {
        entity: e_id,
        offset: 0,
        remove: 0,
        insert: "edit-1".into(),
        writer: Writer {
            id: id("writer"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        follows: None,
    };
    let d1_lin = Lineage {
        written_from: BTreeSet::from([p_key.clone()]),
        sources: BTreeMap::from([(
            p_key.clone(),
            SourceMark::Seen {
                place: world("wa"),
                written: Moment(15),
                level: level::PUBLIC,
            },
        )]),
        ..Lineage::default()
    };
    v.apply(
        Batch::new()
            .put(Draft::of(
                d1_key.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &d1_edit,
            ))
            .put(Draft::new(
                lineage_key(&d1_key),
                KIND_LINEAGE,
                world("wa"),
                bytes(&d1_lin),
            )),
        &stamp(20, "dag-d1"),
    );

    // Must NOT false-cycle: P remains proved at PUBLIC!
    let view = v.core_view(owner());
    let p_row = view.get(&p_key).expect("p visible");
    let ws_p = view
        .word_sources(&p_key, p_row.version())
        .expect("D1 -> P -> E DAG must not false-cycle");
    assert_eq!(ws_p.max, level::PUBLIC);

    // Also sibling D2 -> D1 while Q -> D1 must not false-cycle and still picks up D2's RESTRICTED source.
    let s_r = put_entity(&mut v, "dag-restricted", world("wa"), level::RESTRICTED, 22);
    let d2_key = document_key(e_id, 2, id("writer"));
    let d2_edit = DocumentEdit {
        entity: e_id,
        offset: 6,
        remove: 0,
        insert: "-edit-2".into(),
        writer: Writer {
            id: id("writer"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        follows: Some(1),
    };
    let d2_lin = Lineage {
        written_from: BTreeSet::from([d1_key.clone(), s_r.clone()]),
        sources: BTreeMap::from([
            (
                d1_key.clone(),
                SourceMark::Seen {
                    place: world("wa"),
                    written: Moment(20),
                    level: level::PUBLIC,
                },
            ),
            (
                s_r.clone(),
                SourceMark::Seen {
                    place: world("wa"),
                    written: Moment(22),
                    level: level::RESTRICTED,
                },
            ),
        ]),
        ..Lineage::default()
    };
    v.apply(
        Batch::new()
            .put(Draft::of(
                d2_key.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &d2_edit,
            ))
            .put(Draft::new(
                lineage_key(&d2_key),
                KIND_LINEAGE,
                world("wa"),
                bytes(&d2_lin),
            )),
        &stamp(25, "dag-d2"),
    );
    let q_key = card_key("dag-q");
    let q_lin = Lineage {
        written_from: BTreeSet::from([d1_key.clone()]),
        sources: BTreeMap::from([(
            d1_key.clone(),
            SourceMark::Seen {
                place: world("wa"),
                written: Moment(20),
                level: level::PUBLIC,
            },
        )]),
        ..Lineage::default()
    };
    let mut b_q = Batch::new()
        .put(card_draft(&q_key, world("wa"), "from-d1"))
        .put(Draft::new(
            lineage_key(&q_key),
            KIND_LINEAGE,
            world("wa"),
            bytes(&q_lin),
        ));
    let st_q = stamp(30, "dag-q");
    // Must refuse PUBLIC (D2 raises E's doc floor to RESTRICTED), and accept RESTRICTED (no false cycle).
    assert!(seal_word_band(&v.snap(), &mut b_q, &q_key, &st_q, level::PUBLIC).is_err());
    seal_word_band(&v.snap(), &mut b_q, &q_key, &st_q, level::RESTRICTED)
        .expect("seal q at RESTRICTED without false cycle");
    v.apply(b_q, &st_q);
    let view2 = v.core_view(owner());
    let q_row = view2.get(&q_key).expect("q visible");
    let ws_q = view2
        .word_sources(&q_key, q_row.version())
        .expect("q proved");
    assert_eq!(ws_q.max, level::RESTRICTED);

    // 2. Unstamped plain source carrying a RESTRICTED source must preserve RESTRICTED floor transitively.
    let e_res = put_entity(&mut v, "trans-res", world("wa"), level::RESTRICTED, 40);
    let p_mid = card_key("trans-unstamped-mid");
    let mid_lin = Lineage {
        written_from: BTreeSet::from([e_res.clone()]),
        sources: BTreeMap::from([(
            e_res.clone(),
            SourceMark::Seen {
                place: world("wa"),
                written: Moment(40),
                level: level::RESTRICTED,
            },
        )]),
        ..Lineage::default()
    };
    v.apply(
        Batch::new()
            .put(card_draft(&p_mid, world("wa"), "mid"))
            .put(Draft::new(
                lineage_key(&p_mid),
                KIND_LINEAGE,
                world("wa"),
                bytes(&mid_lin),
            )),
        &stamp(42, "mid"),
    );
    let p_top = card_key("trans-top");
    // Unflattened lineage naming only p_mid at UNSTAMPED (2): must still fail sealing at SENSITIVE (2)!
    let top_lin = Lineage {
        written_from: BTreeSet::from([p_mid.clone()]),
        sources: BTreeMap::from([(
            p_mid.clone(),
            SourceMark::Seen {
                place: world("wa"),
                written: Moment(42),
                level: level::UNSTAMPED,
            },
        )]),
        ..Lineage::default()
    };
    let mut b_top = Batch::new()
        .put(card_draft(&p_top, world("wa"), "top"))
        .put(Draft::new(
            lineage_key(&p_top),
            KIND_LINEAGE,
            world("wa"),
            bytes(&top_lin),
        ));
    let st_top = stamp(45, "top");
    assert!(
        seal_word_band(&v.snap(), &mut b_top, &p_top, &st_top, level::SENSITIVE).is_err(),
        "unstamped intermediate plain source with RESTRICTED input cannot be sealed at SENSITIVE"
    );
    seal_word_band(&v.snap(), &mut b_top, &p_top, &st_top, level::RESTRICTED)
        .expect("seal top at RESTRICTED");
    v.apply(b_top, &st_top);

    // 3. Mismatched mark kind fails closed as Unproved.
    let bad_mark_row = card_key("bad-mark-kind");
    v.apply(
        Batch::new()
            .put(card_draft(&bad_mark_row, world("wa"), "x"))
            .put(Draft::new(
                mark_key_of(&bad_mark_row),
                KIND_DELETE_MARK,
                world("wa"),
                bytes(&Mark::Redacted { at: Moment(50) }),
            )),
        &stamp(50, "bad-mark"),
    );
    let v_bad = v.core_view(owner());
    let bad_r = v_bad.get(&bad_mark_row).expect("core sees row");
    assert!(
        v_bad.word_sources(&bad_mark_row, bad_r.version()).is_none(),
        "mismatched mark kind must fail closed"
    );

    // 4. Served document edit whose owner entity is erased in an inner commit makes sources() Unproved.
    let oe_id = entity_id(&KIND_PAGE, b"inner-doc-owner");
    let oe_key = entity_key(oe_id);
    let mut oe_body = EntityBody::new(KIND_PAGE.clone(), "owner");
    oe_body.level = level::PUBLIC;
    let od_key = document_key(oe_id, 1, id("writer"));
    let od_edit = DocumentEdit {
        entity: oe_id,
        offset: 0,
        remove: 0,
        insert: "hello".into(),
        writer: Writer {
            id: id("writer"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        follows: None,
    };
    v.apply(
        Batch::new()
            .put(entity_draft(oe_id, world("wa"), &oe_body))
            .put(Draft::of(
                od_key.clone(),
                KIND_DOCUMENT_EDIT,
                world("wa"),
                &od_edit,
            )),
        &stamp(60, "od-init"),
    );
    let v_doc = v.core_view(owner());
    let od_row = v_doc.get(&od_key).expect("od visible");
    assert_eq!(
        v_doc.word_sources(&od_key, od_row.version()).unwrap().max,
        level::PUBLIC
    );
    v.apply(
        Batch::new()
            .delete(od_key.clone())
            .delete(oe_key.clone())
            .put(Draft::new(
                mark_key_of(&oe_key),
                KIND_ERASE_MARK,
                world("wa"),
                bytes(&Mark::Erased {
                    at: Moment(65),
                    case: oe_key.clone(),
                    stage: PresenceState::ErasedSweepOwed,
                    detail: None,
                    kind: Some(KIND_PAGE.clone()),
                }),
            )),
        &stamp(65, "od-erase-owner"),
    );
    v_doc.see_own_inner_commit(v.snap());
    assert!(v_doc.word_sources(&od_key, od_row.version()).is_none());
    assert_eq!(v_doc.sources(), core_scope::reader::Sources::Unproved);
}
