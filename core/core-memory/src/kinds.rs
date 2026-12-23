//! The declarations of Memory's own kinds: travel class, what is indexed, what is erased with each
//! (DESIGN.md 4.2 item 1; step 2, 5.2 D1). A pack declares its own kinds of Memory's shapes with
//! the same tables: records in `memory.record`, entities in `memory.entity`, claims in `memory.claim`.
//! Since the second pass the list holds the index's kinds too (`index::index_kinds`), so the Gate
//! reads one list of Memory's kinds.

use crate::TABLE_ENTITY;
use crate::contact::KIND_CONTACT;
use crate::shapes::{
    KIND_ARCHIVE_MARK, KIND_CLAIM, KIND_DELETE_MARK, KIND_DOCUMENT_EDIT, KIND_EDGE,
    KIND_ERASE_MARK, KIND_ERASE_SWEPT, KIND_ERASED_BY_KEY, KIND_LINEAGE, KIND_RECORD,
    KIND_REDACTION_MARK, TABLE_ARCHIVED, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE,
    TABLE_ERASE_SWEPT, TABLE_ERASED_BY_KEY, TABLE_LINEAGE, TABLE_MARK, TABLE_RECORD,
};
use core_rows::store::{Indexed, KindDecl, OverLive, Shape};

/// Memory's own kinds.
pub fn kinds() -> Vec<KindDecl> {
    // What goes with any content row: its lineage row and its archive mark (by its key). What was
    // derived from it goes by lineage, whatever its kind; a declaration cannot list that.
    let with_any_row = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];

    let mut record = KindDecl::new(KIND_RECORD, TABLE_RECORD, Shape::Record);
    record.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
    record.erased_with = with_any_row.clone();

    let mut claim = KindDecl::new(KIND_CLAIM, TABLE_CLAIM, Shape::Claim).both_stand();
    claim.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    claim.erased_with = with_any_row.clone();

    let mut contact =
        KindDecl::new(KIND_CONTACT, TABLE_ENTITY, Shape::Entity { document: None }).both_stand();
    contact.indexed = Indexed {
        words: true,
        vector: false,
        graph: true,
    };
    contact.erased_with = [
        vec![
            KIND_CLAIM,
            KIND_EDGE,
            KIND_DOCUMENT_EDIT,
            crate::text_ops::KIND_DOCUMENT_OP,
            crate::layout_ops::KIND_LAYOUT_OP,
        ],
        with_any_row.clone(),
    ]
    .concat();

    let mut edit = KindDecl::new(KIND_DOCUMENT_EDIT, TABLE_DOCUMENT, Shape::Table).both_stand();
    edit.erased_with = with_any_row.clone();
    // Need G37: a text operation is a row of the same table, and goes as an edit goes.
    let mut op = KindDecl::new(
        crate::text_ops::KIND_DOCUMENT_OP,
        TABLE_DOCUMENT,
        Shape::Table,
    );
    op.erased_with = with_any_row.clone();
    // Need G48: a layout operation is a row of the same table too, and goes as an edit goes.
    let mut layout_op = KindDecl::new(
        crate::layout_ops::KIND_LAYOUT_OP,
        TABLE_DOCUMENT,
        Shape::Table,
    );
    layout_op.erased_with = with_any_row.clone();

    let mut edge = KindDecl::new(KIND_EDGE, TABLE_EDGE, Shape::Table);
    edge.indexed = Indexed {
        words: false,
        vector: false,
        graph: true,
    };
    edge.erased_with = with_any_row.clone();

    // A row leaves a machine with its lineage, or does not leave (ARCH-0099 C4).
    let lineage = KindDecl::new(KIND_LINEAGE, TABLE_LINEAGE, Shape::Table);

    // The marks travel and are kept for good; a restore over a live vault never lifts one (RP-3).
    let mark = |name| {
        let mut k = KindDecl::new(name, TABLE_MARK, Shape::Table);
        k.over_live = OverLive::Live;
        k
    };

    let archive = KindDecl::new(KIND_ARCHIVE_MARK, TABLE_ARCHIVED, Shape::Table)
        .stays_on_one_machine(
            "an archive is a local mark; it does not travel as a delete (step 3, 1.5)",
        );

    // Third pass: each machine sweeps its own old carriers; the record of it says nothing of another's.
    let mut swept = KindDecl::new(KIND_ERASE_SWEPT, TABLE_ERASE_SWEPT, Shape::Table)
        .stays_on_one_machine(
            "a machine's sweep of its own old carriers says nothing of another machine's",
        );
    swept.over_live = OverLive::Live;

    // Each machine keeps its own way to the erase marks it holds: a copy of the marks alone starts without one,
    // and finds them by the scan until it is built there (`crate::marks::erase_marks_by_key`).
    let mut by_key = KindDecl::new(KIND_ERASED_BY_KEY, TABLE_ERASED_BY_KEY, Shape::Table)
        .stays_on_one_machine(
            "a machine's own way to the erase marks it holds; each builds it from its marks",
        );
    by_key.over_live = OverLive::Live;

    vec![
        // Evidence about a kept part is a Record, not an index entry of
        // the keeper tables. Only the ingest power is admitted at the
        // pack record door; Memory builds the lineage and both indexes.
        KindDecl {
            name: core_base::register::Name::new("memory.conversation.part"),
            writer_admission: vec![core_base::register::Name::new("talk.session.ingest")],
            ..record.clone()
        },
        record,
        claim,
        contact,
        edit,
        op,
        layout_op,
        edge,
        lineage,
        mark(KIND_REDACTION_MARK),
        mark(KIND_DELETE_MARK),
        mark(KIND_ERASE_MARK),
        archive,
        swept,
        by_key,
        // The row only named holders read: a held row's holders travel with it, as its lineage does.
        KindDecl::new(core_rows::memory::KIND_HOLDERS, core_rows::memory::TABLE_HOLDERS, Shape::Table),
        // PERSONBAND-OWNER-READ: the Owner's access log of this machine's acts; the Gate writes it, no body does.
        KindDecl::new(core_rows::memory::KIND_OWNER_ACCESS, core_rows::memory::TABLE_OWNER_ACCESS, Shape::Table)
            .stays_on_one_machine("the Owner's access log names the acts of this machine; a second machine judges its own"),
        // Need TASK-ABOUT-READ: an entity's erase-only bind to a row travels as the entity does.
        KindDecl::new(crate::goes_with::KIND_GOES_WITH, crate::goes_with::TABLE_GOES_WITH, Shape::Table),
    ]
    .into_iter()
    .chain(kept_kinds(&with_any_row))
    .chain(crate::index::index_kinds())
    .collect()
}

/// Need G50: the four kinds of a person's conversation (`core_rows::conversation`), each in its own table, written
/// only by the one pack that fills the keeper port, each row born once. Nothing indexes them: the keeper keeps the
/// order of a thread in a table of its own, so Memory makes no index row of one, and a put of one is forged. A
/// conversation's sessions, turns and messages, and a turn's messages, go with its erase: their keys hang on its key.
fn kept_kinds(with_any_row: &[core_base::register::Name]) -> Vec<KindDecl> {
    use core_rows::conversation::{
        KEPT_TABLES, OPERATION_CREATE_ONCE, PORT_CONVERSATION_KEEPER, TABLE_CONVERSATION,
        TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN,
    };
    use core_rows::store::KeeperPort;
    KEPT_TABLES
        .iter()
        .map(|table| {
            let mut kind = KindDecl::new(table.clone(), table.clone(), Shape::Table);
            kind.erased_with = with_any_row.to_vec();
            if *table == TABLE_CONVERSATION {
                kind.erased_with
                    .extend([TABLE_SESSION, TABLE_TURN, TABLE_MESSAGE]);
            } else if *table == TABLE_TURN {
                kind.erased_with.push(TABLE_MESSAGE);
            }
            kind.keeper_port = Some(KeeperPort {
                port: PORT_CONVERSATION_KEEPER,
                operation: OPERATION_CREATE_ONCE,
            });
            kind
        })
        .collect()
}
