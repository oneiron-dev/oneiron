//! Compiled file-keeping packs for tests of `Declaration::file_kinds` and `CoreCalls::artifact_file_place`.

use super::{Pack, declared, encode, pack_of, says, writes};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::powers;
use core_pack_api::{Answer, FileKindDecl, file_version_key};
use core_rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_rows::scope::{Place, level};
use core_rows::store::{BlobHash, Draft, KindDecl, ReaderRule, RowKey, Shape};
use serde::{Deserialize, Serialize};

/// The version row written by [`FilePack`], using its own field names (`rev`, `digest`, `retired`).
#[derive(Serialize, Deserialize)]
struct EditionRow {
    rev: u64,
    digest: BlobHash,
    retired: bool,
}

/// Specification of a compiled pack that keeps files and versions under custom names, optionally
/// declaring them in `Declaration::file_kinds`.
#[derive(Clone)]
pub struct FilePack {
    pub pack: Name,
    pub file_kind: Name,
    pub version_kind: Name,
    pub version_table: Name,
    pub read_verb: Name,
    pub upload_verb: Name,
    pub archive_verb: Name,
    pub declared: bool,
}

impl FilePack {
    /// A custom file pack whose pack, kind, table, field, and verb names share nothing with
    /// `artifacts`.
    pub fn cabinet() -> Self {
        Self {
            pack: Name::new("cabinet"),
            file_kind: Name::new("cabinet.sheet"),
            version_kind: Name::new("cabinet.edition"),
            version_table: Name::new("cabinet.edition_rows"),
            read_verb: Name::new("cabinet.look"),
            upload_verb: Name::new("cabinet.keep"),
            archive_verb: Name::new("cabinet.retire"),
            declared: true,
        }
    }

    /// Build the compiled pack ready for [`super::Lab::with_packs`] or [`super::Lab::bare`].
    pub fn build(&self) -> Pack {
        let file_decl = KindDecl::new(
            self.file_kind.clone(),
            TABLE_ENTITY,
            Shape::Entity { document: None },
        );
        let version_decl = KindDecl::new(
            self.version_kind.clone(),
            self.version_table.clone(),
            Shape::Table,
        )
        .read_by(ReaderRule::ReadersOfSources);

        let mut d = declared(self.pack.clone(), &[self.read_verb.clone()]);
        d.kinds = vec![file_decl.clone(), version_decl.clone()];
        d.verbs.push(writes(&self.pack, &self.upload_verb));
        d.verbs.push(writes(&self.pack, &self.archive_verb));
        d.grant_asked.powers.insert(powers::READ);
        if self.declared {
            d.file_kinds = vec![FileKindDecl {
                kind: self.file_kind.clone(),
                version_kind: self.version_kind.clone(),
                number_field: "rev".into(),
                bytes_field: "digest".into(),
                archived_field: "retired".into(),
                read_verb: self.read_verb.clone(),
            }];
        }

        let spec = self.clone();
        pack_of(d, move |run| {
            let wcx = WriteContext {
                writer: Writer {
                    id: run.cx.actor.id,
                    class: WriterClass::Human,
                },
                at: run.cx.at,
            };
            if *run.verb == spec.upload_verb {
                let bytes: Vec<u8> = run.args();
                let hash = run.core.stage_blob(&bytes)?;
                let (EntityId(file), batch) = run.core.memory().put_entity(
                    run.view,
                    &file_decl,
                    &wcx,
                    NewEntity {
                        origin: run.cx.act.to_stored().to_vec(),
                        place: run.cx.place,
                        label: "picture.png".into(),
                        fields: Default::default(),
                        level: level::PRIVATE,
                        document: None,
                        source: Source::UserStated,
                        written_from: Vec::new(),
                    },
                )?;
                let vkey = file_version_key(spec.version_table.clone(), file, 1);
                let vrow = EditionRow {
                    rev: 1,
                    digest: hash,
                    retired: false,
                };
                let vdraft =
                    Draft::in_form(vkey.clone(), spec.version_kind.clone(), run.cx.place, &vrow)
                        .expect("version draft");
                let beside = run.core.memory().put_table_row_in_batch(
                    run.view,
                    &version_decl,
                    &wcx,
                    vdraft,
                    &[RowKey::by_id(TABLE_ENTITY, file)],
                    &batch,
                )?;
                return Ok(Answer {
                    output: encode(&file),
                    batch: batch.and(beside).use_blob(vkey, hash),
                    ..Answer::default()
                });
            }
            if *run.verb == spec.archive_verb {
                let (file, version): (Id, u64) = run.args();
                let vkey = file_version_key(spec.version_table.clone(), file, version);
                let existing = run.view.get(&vkey).expect("standing version row");
                let old: EditionRow = existing.read_in_form().expect("valid edition row");
                let retired = EditionRow {
                    retired: true,
                    ..old
                };
                let vdraft = Draft::in_form(
                    vkey.clone(),
                    spec.version_kind.clone(),
                    existing.place,
                    &retired,
                )
                .expect("retired version draft");
                let batch = run.core.memory().put_table_row(
                    run.view,
                    &version_decl,
                    &wcx,
                    vdraft,
                    &[RowKey::by_id(TABLE_ENTITY, file)],
                )?;
                return Ok(Answer {
                    batch,
                    ..Answer::default()
                });
            }
            Ok(says(&()))
        })
    }
}

/// A compiled pack with one read verb `probe_verb` that calls `CoreCalls::artifact_file_place`
/// and returns its `Option<Place>`.
pub fn file_probe_pack(pack: Name, probe_verb: Name) -> Pack {
    let d = declared(pack, std::slice::from_ref(&probe_verb));
    pack_of(d, move |run| {
        let (file, version): (Id, u64) = run.args();
        let place: Option<Place> = run.core.artifact_file_place(file, version);
        Ok(says(&place))
    })
}
