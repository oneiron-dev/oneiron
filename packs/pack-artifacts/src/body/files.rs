//! Files and their numbered versions: the list, the reads, the upload, the export, the archive of a version; and
//! this pack's own entries of the port `artifacts.kind`, for plain files.

use super::{
    Act, CACHE_IMMUTABLE, CACHE_NO_CACHE, content_etag, done, encode, file_key, file_of, is_file,
    parse_encoding, refuse, version_key,
};
use crate::anchor_text::text::{carry_text_span, decoded, find_in_text, is_text_media_type, text_span, text_units};
use crate::anchor_text::{CarryRefused, CharSpan};
use crate::forms::*;
use crate::serve_check::export_presentation_well_formed;
use crate::version_numbering::{Head, Placement, check_named_version, place_version};
use crate::{keys, kinds, port, purposes, receipts, tables, words};
use base64::{Engine, engine::general_purpose::STANDARD};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, NewEntity, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{
    Batch, BlobHash, BlobUploadFinished, ByteRange, Draft, Expected, Row, RowKey,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The most files one `artifacts.list` answers: a ceiling in code on a count the caller chose.
pub const LIST_COUNT_CEILING: u32 = 1024;

/// The key of a file's numbering row: the file's stored id, then `/n`.
fn numbering_key(file: Id) -> RowKey {
    RowKey::new(tables::VERSION, [file.to_stored().as_slice(), b"/n"].concat())
}

/// Where a new version lands: in a file made by this act (an Entity at `origin`; the same origin is the same
/// file), or in a file that stands.
pub(super) enum Target {
    New { origin: Vec<u8>, place: Place },
    Standing(Id),
}

/// The bytes of a new version: in hand, or staged already by this act.
#[derive(Clone, Copy)]
enum VersionBytes<'a> {
    Whole(&'a [u8]),
    Staged { hash: BlobHash, length: u64 },
}

/// A file's numbering row, the greatest number ever given, and the head. All none for a file with no version yet.
#[derive(Default)]
struct Numbering {
    row: Option<Row>,
    high_water: Option<u64>,
    head: Option<Head>,
}

/// What the call that finishes an upload says the whole is, judged.
struct Finish {
    target: Target,
    name: String,
    media_type: String,
    made_from: Option<VersionAsked>,
    blake3: Option<[u8; 32]>,
    sha256: Option<[u8; 32]>,
}

/// The bytes an upload or a piece of one carries: raw or in base64, never both. Neither is no bytes.
fn decode_upload_bytes(bytes: Vec<u8>, bytes_b64: Option<String>) -> Result<Vec<u8>, Refusal> {
    match bytes_b64 {
        Some(_) if !bytes.is_empty() => Err(refuse(words::FORM_REFUSED, "provide either bytes or bytes_b64, not both")),
        Some(text) => STANDARD.decode(text).map_err(|why| refuse(words::INVALID_ENCODING, format!("bytes_b64 is not standard base64: {why}"))),
        None => Ok(bytes),
    }
}

/// Compares every byte whatever the first ones are.
fn same_digest(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0, |differs, (a, b)| differs | (a ^ b)) == 0
}

fn seen(version: VersionRow, row: &Row) -> VersionSeen {
    VersionSeen { number: version.number, hash: version.hash, bytes: version.bytes, before: version.before, made_from: version.made_from, name: version.name, media_type: version.media_type, archived: version.archived, writer: row.stamp.who, written: row.stamp.when }
}

/// The stretch `from..from + len` of bytes `total` long, cut at the end; a start past the end is refused.
pub(crate) fn stretch(total: u64, from: u64, len: Option<u64>) -> Result<ByteRange, Refusal> {
    if from > total {
        return Err(refuse(words::FORM_REFUSED, "the stretch asked for starts past the end of the bytes"));
    }
    Ok(ByteRange { from, len: len.map_or(total - from, |len| len.min(total - from)) })
}

fn span_of(span: CharSpan) -> Vec<u8> {
    encode(&TextSpan { start: span.start, end: span.end })
}

impl Act<'_> {
    /// The versions of a file as its rows give them to this act, ascending by number.
    pub(super) fn version_rows(&self, file: Id) -> Vec<(VersionRow, Row)> {
        let prefix = [file.to_stored().as_slice(), b"/v/"].concat();
        let rows = self.view.scan(&tables::VERSION, &prefix).into_iter().filter(|(_, row)| row.kind == kinds::VERSION);
        rows.filter_map(|(_, row)| row.read_in_form::<VersionRow>().ok().map(|version| (version, row))).collect()
    }

    /// One version of a file that stands: the one numbered, or the head (the greatest that is not archived). An
    /// archived version is answered to no read: it is restored first.
    pub(super) fn version_named(&self, file: Id, number: Option<u64>) -> Result<(VersionRow, Row), Refusal> {
        let rows = self.version_rows(file);
        let found = match number {
            Some(number) => rows.into_iter().find(|(version, _)| version.number == number),
            None => rows.into_iter().rev().find(|(version, _)| !version.archived),
        }
        .filter(|(version, _)| !version.archived);
        check_named_version(number.unwrap_or(1), found.is_some()).map_err(|why| refuse(words::NO_SUCH_VERSION, format!("no such version of the file stands ({why:?})")))?;
        found.ok_or_else(|| refuse(words::NO_SUCH_VERSION, "no version of the file stands"))
    }

    /// `artifacts.list`: the files at the act's place.
    pub(super) fn list(&self, asked: ListAsked) -> Result<Answer, Refusal> {
        if asked.count > LIST_COUNT_CEILING {
            return Err(refuse(words::OVER_CEILING, format!("one list answers at most {LIST_COUNT_CEILING} files (the ceiling LIST_COUNT_CEILING)")));
        }
        let filter = Filter { kinds: vec![kinds::FILE], inside: Some(self.cx.place), ..Filter::default() };
        let after = asked.after.map(|file| file.to_stored());
        let rows = match asked.count {
            0 => Vec::new(),
            count => self.core.memory().read_rows_after(self.view, &TABLE_ENTITY, &filter, b"", after.as_ref().map(|key| key.as_slice()), count as usize),
        };
        let files: Vec<FileSeen> = rows
            .into_iter()
            .filter_map(|seen| {
                let file = Id::from_stored(&seen.key.key)?;
                let head = self.version_rows(file).iter().rev().find(|(version, _)| !version.archived).map(|(version, _)| version.number);
                Some(FileSeen { file, name: seen.row.read::<EntityBody>()?.label, head })
            })
            .collect();
        Ok(done(&files, Batch::new()))
    }

    /// `artifacts.versions`: the kind's filler answers.
    pub(super) fn versions(&self, asked: ArtifactAsked) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let versions: Vec<VersionSeen> = self.ask(&artifact, port::VERSIONS, &asked)?;
        Ok(done(&versions, Batch::new()))
    }

    /// `artifacts.units`: the address of each part of one version, as the kind's filler answers it.
    pub(super) fn units(&self, asked: VersionAsked) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let units: Vec<Unit> = self.ask(&artifact, port::UNITS, &asked)?;
        Ok(done(&units, Batch::new()))
    }

    /// `artifacts.read`: one stretch in raw or base64, or a whole-version media descriptor.
    pub(super) fn read(&self, asked: ReadAsked) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let pinned_version = asked.version.is_some();
        let mut read = if asked.encoding.as_deref() == Some("media_ref") {
            self.read_media_ref(artifact, asked)?
        } else {
            let base64 = parse_encoding(asked.encoding.as_deref())?;
            let from = asked.from;
            let len = asked.len;
            let mut read = self.read_range(artifact, asked)?;
            let range = stretch(read.total, from, len)?;
            read.etag = Some(content_etag(&read.hash, read.total, range));
            if base64 {
                read.bytes_b64 = Some(STANDARD.encode(&read.bytes));
                read.bytes = Vec::new();
            }
            read
        };
        read.cache_control = Some(
            if pinned_version {
                CACHE_IMMUTABLE
            } else {
                CACHE_NO_CACHE
            }
            .into(),
        );
        Ok(done(&read, Batch::new()))
    }

    /// Use the same visible version and blob binding as a byte read. Even a request for a
    /// zero-length stretch needs the start of the file to probe its dimensions.
    fn read_media_ref(&self, artifact: Row, asked: ReadAsked) -> Result<BytesRead, Refusal> {
        let probe = ReadAsked {
            artifact: asked.artifact.clone(),
            from: 0,
            len: Some(crate::media::MEDIA_PROBE_MAX_BYTES),
            ..asked
        };
        let mut read = self.read_range(artifact, probe)?;
        stretch(read.total, asked.from, asked.len)?;
        let media_ref = crate::media::build_media_ref(
            asked.artifact,
            read.version,
            read.hash,
            read.name.clone(),
            read.media_type.clone(),
            read.total,
            &read.bytes,
        );
        read.bytes = Vec::new();
        read.etag = Some(media_ref.etag.clone());
        read.media_ref = Some(media_ref);
        Ok(read)
    }

    /// A plain file's bytes are this pack's own rows'; another kind's filler answers its file whole.
    fn read_range(&self, artifact: Row, asked: ReadAsked) -> Result<BytesRead, Refusal> {
        if let Some(file) = file_of(&asked.artifact).filter(|_| is_file(&artifact)) {
            let (version, _) = self.version_named(file, asked.version)?;
            let bytes = self.core.read_blob(
                self.view,
                &version_key(file, version.number),
                &version.hash,
                stretch(version.bytes, asked.from, asked.len)?,
            )?;
            return Ok(BytesRead {
                version: version.number,
                hash: version.hash,
                total: version.bytes,
                name: version.name,
                media_type: version.media_type,
                bytes,
                bytes_b64: None,
                not_modified: None,
                etag: None,
                cache_control: None,
                media_ref: None,
            });
        }
        let versions: Vec<VersionSeen> = self.ask(&artifact, port::VERSIONS, &ArtifactAsked { artifact: asked.artifact.clone() })?;
        let version = versions.iter().rev().filter(|version| !version.archived).find(|version| asked.version.is_none_or(|number| number == version.number));
        let version = version.ok_or_else(|| refuse(words::NO_SUCH_VERSION, "no such version of the artifact stands"))?;
        let file: FileMade = self.ask(&artifact, port::FILE, &VersionAsked { artifact: asked.artifact, version: version.number })?;
        let total = file.bytes.len() as u64;
        let range = stretch(total, asked.from, asked.len)?;
        let bytes = file.bytes[range.from as usize..(range.from + range.len) as usize].to_vec();
        // The hash answered is of the file handed out, not what the filler says of the version: a reader can check it.
        Ok(BytesRead {
            version: version.number,
            hash: BlobHash::of(&file.bytes),
            total,
            name: file.name,
            media_type: file.media_type,
            bytes,
            bytes_b64: None,
            not_modified: None,
            etag: None,
            cache_control: None,
            media_ref: None,
        })
    }

    /// `artifacts.upload`: a new file, or a new version of one.
    pub(super) fn upload(&self, upload: Upload) -> Result<Answer, Refusal> {
        let bytes = decode_upload_bytes(upload.bytes, upload.bytes_b64)?;
        let target = self.upload_target(upload.file, upload.made_from.as_ref())?;
        let (uploaded, batch) = self.add_version(
            target,
            &upload.name,
            &upload.media_type,
            &bytes,
            upload.fork_from,
            upload.made_from,
        )?;
        Ok(if uploaded.new_version {
            done(&uploaded, batch).ending_in(receipts::UPLOADED)
        } else {
            done(&uploaded, batch)
        })
    }

    /// Where an upload lands, once what it says it was made from is judged.
    fn upload_target(&self, file: Option<Id>, made_from: Option<&VersionAsked>) -> Result<Target, Refusal> {
        let target = match file {
            None => Target::New { origin: self.cx.act.to_stored().to_vec(), place: self.cx.place },
            Some(file) if self.has_page_manifest(file) => {
                return Err(refuse(
                    words::FORM_REFUSED,
                    "update a page with artifacts.revise, not with an upload",
                ));
            }
            Some(file) => Target::Standing(file),
        };
        // What the upload says it was made from is the caller's word: the artifact is shown to this act at its place
        // and the version stands, or nothing is written.
        if let Some(from) = made_from {
            let origin = self.artifact(&from.artifact)?;
            self.version_stands(&from.artifact, &origin, from.version)?;
        }
        Ok(target)
    }

    /// `artifacts.upload_chunk`: one piece of an upload that comes over several acts. The core keeps the pieces, for
    /// this caller at this place alone; the act that finishes writes one version, by the rules of `artifacts.upload`.
    pub(super) fn upload_chunk(&self, asked: UploadChunk) -> Result<Answer, Refusal> {
        if asked.cancel {
            return self.cancel_upload(&asked);
        }
        let chunk = decode_upload_bytes(asked.bytes, asked.bytes_b64)?;
        if asked.upload_id.is_none() && asked.offset != 0 {
            return Err(refuse(
                words::FORM_REFUSED,
                "an upload opens at offset 0: name its upload_id to go on with it",
            ));
        }
        // The core refuses a piece that does not begin where the upload stands, so this end is the whole's length.
        // Validate the request's own expected_bytes and finish fields BEFORE mutating Gate upload state, so a
        // refused call never alters an open upload's recorded expectation.
        let end = asked.offset.checked_add(chunk.len() as u64);
        if let Some(whole) = asked.expected_bytes {
            if end.is_none_or(|end| end > whole) {
                return Err(refuse(
                    words::FORM_REFUSED,
                    format!("this piece ends past the {whole} bytes the upload says it has"),
                ));
            }
            if asked.finish && end != Some(whole) {
                return Err(refuse(
                    words::FORM_REFUSED,
                    format!("the upload says it has {whole} bytes, and it ends before them"),
                ));
            }
        }
        let finish = match asked.finish {
            true => Some(self.checked_finish(asked.file, asked.name, asked.media_type, asked.fork_from, asked.made_from, [asked.expected_blake3, asked.expected_sha256])?),
            false => None,
        };
        // Read any previously promised expected_bytes without mutating Gate yet; validate agreement and
        // finish length before persisting a newly declared total or appending bytes.
        let effective_expected = match asked.upload_id {
            Some(id) => {
                let stored = self.expect_upload_bytes(id, None)?;
                if let (Some(prev), Some(next)) = (stored, asked.expected_bytes)
                    && prev != next
                {
                    return Err(refuse(
                        words::FORM_REFUSED,
                        format!("this upload already promised {prev} bytes, not {next}"),
                    ));
                }
                let effective = stored.or(asked.expected_bytes);
                if let Some(whole) = effective {
                    if end.is_none_or(|end| end > whole) {
                        return Err(refuse(
                            words::FORM_REFUSED,
                            format!(
                                "this piece ends past the {whole} bytes the upload says it has"
                            ),
                        ));
                    }
                    if asked.finish && end != Some(whole) {
                        return Err(refuse(
                            words::FORM_REFUSED,
                            format!(
                                "the upload says it has {whole} bytes, and it ends before them"
                            ),
                        ));
                    }
                }
                if let Some(whole) = asked.expected_bytes {
                    // R2-07: verify the caller's offset matches the upload's current position
                    // via a zero-byte probe BEFORE mutating stored expected_bytes, so a stale
                    // wrong-offset retry (409) never locks in an invalid length promise.
                    if stored.is_none() {
                        let _ = self
                            .core
                            .append_blob_upload(id, asked.offset, &[])
                            .map_err(map_upload_expect_refusal)?;
                    }
                    self.expect_upload_bytes(id, Some(whole))?;
                }
                effective
            }
            None => asked.expected_bytes,
        };
        let (upload_id, offset) = match asked.upload_id {
            // An empty piece is appended too: it proves the offset and keeps the upload open.
            Some(id) => (id, self.core.append_blob_upload(id, asked.offset, &chunk).map_err(map_upload_expect_refusal)?),
            None => self.open_upload(&chunk, asked.expected_bytes)?,
        };
        let Some(finish) = finish else {
            return Ok(done(
                &UploadChunked {
                    upload_id,
                    offset,
                    done: false,
                    cancelled: false,
                    uploaded: None,
                },
                Batch::new(),
            ));
        };
        let finished = self
            .core
            .finish_blob_upload(upload_id)
            .map_err(map_upload_expect_refusal)?;
        let differs = |expected: Option<[u8; 32]>, found: &[u8; 32]| {
            expected.is_some_and(|expected| !same_digest(&expected, found))
        };
        // A refusal from here on leaves nothing: the act's end removes bytes no row uses.
        if effective_expected.is_some_and(|whole| whole != finished.bytes)
            || differs(finish.blake3, &finished.hash.0)
            || differs(finish.sha256, &finished.sha256)
        {
            return Err(refuse(
                words::FORM_REFUSED,
                "the uploaded bytes are not those the upload says it has: their length or a digest differs",
            ));
        }
        let (uploaded, batch) = self.add_staged_version(
            finish.target,
            &finish.name,
            &finish.media_type,
            &finished,
            asked.fork_from,
            finish.made_from,
        )?;
        let new_version = uploaded.new_version;
        let answer = done(
            &UploadChunked {
                upload_id,
                offset: finished.bytes,
                done: true,
                cancelled: false,
                uploaded: Some(uploaded),
            },
            batch,
        );
        Ok(if new_version {
            answer.ending_in(receipts::UPLOADED)
        } else {
            answer
        })
    }

    fn expect_upload_bytes(&self, upload_id: Id, expected_bytes: Option<u64>) -> Result<Option<u64>, Refusal> {
        self.core
            .expect_blob_upload_bytes(upload_id, expected_bytes)
            .map_err(map_upload_expect_refusal)
    }

    fn cancel_upload(&self, asked: &UploadChunk) -> Result<Answer, Refusal> {
        let Some(upload_id) = asked
            .upload_id
            .filter(|_| !asked.finish && asked.bytes.is_empty() && asked.bytes_b64.is_none())
        else {
            return Err(refuse(
                words::FORM_REFUSED,
                "a cancel names its upload_id, carries no piece and does not finish",
            ));
        };
        self.core.cancel_blob_upload(upload_id)?;
        Ok(done(&UploadChunked { upload_id, offset: 0, done: true, cancelled: true, uploaded: None }, Batch::new()))
    }

    /// Opens an upload with its first piece and optional declared length. A piece or length check
    /// that is refused leaves no upload open: its id was told to nobody.
    fn open_upload(&self, chunk: &[u8], expected_bytes: Option<u64>) -> Result<(Id, u64), Refusal> {
        let id = self.core.begin_blob_upload()?;
        if let Some(whole) = expected_bytes
            && let Err(refused) = self.expect_upload_bytes(id, Some(whole))
        {
            let _ = self.core.cancel_blob_upload(id);
            return Err(refused);
        }
        if chunk.is_empty() {
            return Ok((id, 0));
        }
        match self.core.append_blob_upload(id, 0, chunk).map_err(map_upload_expect_refusal) {
            Ok(offset) => Ok((id, offset)),
            Err(refused) => {
                let _ = self.core.cancel_blob_upload(id);
                Err(refused)
            }
        }
    }

    /// All a finish can be refused for before the whole is known.
    fn checked_finish(&self, file: Option<Id>, name: Option<String>, media_type: Option<String>, fork_from: Option<u64>, made_from: Option<VersionAsked>, digests: [Option<String>; 2]) -> Result<Finish, Refusal> {
        let (Some(name), Some(media_type)) = (name, media_type) else {
            return Err(refuse(
                words::FORM_REFUSED,
                "the call that finishes an upload gives its name and its media type",
            ));
        };
        self.check_presentation(&name, &media_type)?;
        let digest = |text: Option<String>| {
            let read = text.map(|text| {
                hex::decode_any_case::<32>(&text).ok_or_else(|| {
                    refuse(words::FORM_REFUSED, "an expected digest is 64 hex digits")
                })
            });
            read.transpose()
        };
        let [blake3, sha256] = digests;
        let (blake3, sha256) = (digest(blake3)?, digest(sha256)?);
        let target = self.upload_target(file, made_from.as_ref())?;
        let numbering = match &target {
            Target::New { .. } => Numbering::default(),
            Target::Standing(file) => {
                self.standing_file(*file)?;
                self.numbering(*file)
            }
        };
        // No bytes have this hash, so this judges the fork and the stored numbers alone.
        self.place(file, &numbering, fork_from, &BlobHash([0; 32]))?;
        Ok(Finish { target, name, media_type, made_from, blake3, sha256 })
    }

    /// `artifacts.copy`: ONE act that keeps a new file at the act's place, holding the bytes of one version of a plain
    /// file its caller is shown, wherever that file is kept. The copy is a file of its own, read by the readers of its
    /// own place: it names no original (a version made from another is read by that one's readers alone, and goes with
    /// its erase), so an erase of the original does not reach it.
    pub(super) fn copy(&self, asked: VersionAsked) -> Result<Answer, Refusal> {
        let shown = self.view.get(&asked.artifact).filter(is_file);
        let file = file_of(&asked.artifact).filter(|_| shown.is_some());
        let not_shown = "no file at that key is shown to this act";
        let file = file.ok_or_else(|| refuse(words::NO_SUCH_ARTIFACT, not_shown))?;
        let (version, _) = self.version_named(file, Some(asked.version))?;
        let key = version_key(file, version.number);
        let whole = ByteRange { from: 0, len: version.bytes };
        let bytes = self.core.read_blob(self.view, &key, &version.hash, whole)?;
        let origin = self.cx.act.to_stored().to_vec();
        let target = Target::New { origin, place: self.cx.place };
        let VersionRow { name, media_type, .. } = version;
        let (copy, batch) = self.add_version(target, &name, &media_type, &bytes, None, None)?;
        Ok(done(&copy, batch).ending_in(receipts::UPLOADED))
    }

    /// `artifacts.export`: the kind's filler makes a file of one version; it lands as a version of the artifact's
    /// export file, which says what it was made from. An export is history, not the editable base.
    pub(super) fn export(&self, asked: VersionAsked) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let file: FileMade = self.ask(&artifact, port::FILE, &asked)?;
        let origin = Id::of(purposes::EXPORT, &[asked.artifact.table.as_str().as_bytes(), &asked.artifact.key]).to_stored().to_vec();
        let (uploaded, batch) = self.add_version(Target::New { origin, place: artifact.place }, &file.name, &file.media_type, &file.bytes, None, Some(asked))?;
        Ok(if uploaded.new_version { done(&uploaded, batch).ending_in(receipts::EXPORTED) } else { done(&uploaded, batch) })
    }

    fn has_any_version(&self, file: Id) -> bool {
        let from = [file.to_stored().as_slice(), b"/v/"].concat();
        let to = [file.to_stored().as_slice(), b"/w"].concat();
        !self
            .view
            .scan_range(&tables::VERSION, &from, Some(&to), 1)
            .is_empty()
    }

    fn has_version_above(&self, file: Id, after: u64) -> bool {
        let Some(next) = after.checked_add(1) else {
            return false;
        };
        let from = version_key(file, next).key;
        let to = [file.to_stored().as_slice(), b"/w"].concat();
        !self
            .view
            .scan_range(&tables::VERSION, &from, Some(&to), 1)
            .is_empty()
    }

    fn version_point(&self, file: Id, number: u64) -> Option<VersionRow> {
        self.view
            .get(&version_key(file, number))
            .filter(|row| row.kind == kinds::VERSION)
            .and_then(|row| row.read_in_form::<VersionRow>().ok())
            .filter(|version| version.number == number)
    }

    fn check_presentation(&self, name: &str, media_type: &str) -> Result<(), Refusal> {
        let bound = |key| self.most(key);
        if !export_presentation_well_formed(name, media_type, bound(&keys::EXPORT_NAME_MAX_BYTES), bound(&keys::EXPORT_MEDIA_TYPE_MAX_BYTES)) {
            return Err(refuse(words::FORM_REFUSED, format!("a name and a media type are not empty and within {} and {}", keys::EXPORT_NAME_MAX_BYTES, keys::EXPORT_MEDIA_TYPE_MAX_BYTES)));
        }
        Ok(())
    }

    /// The row of a file that takes a new version: a plain file shown to this act at its place.
    fn standing_file(&self, file: Id) -> Result<Row, Refusal> {
        self.artifact(&file_key(file)).ok().filter(is_file).ok_or_else(|| refuse(words::NO_SUCH_ARTIFACT, "no file with that id is shown to this act at its place"))
    }

    /// How a file's versions are numbered now.
    fn numbering(&self, file: Id) -> Numbering {
        let row = self.view.get(&numbering_key(file));
        let high_water = row
            .as_ref()
            .and_then(|row| row.read_in_form::<NumberingRow>().ok())
            .map(|row| row.high_water);
        let head = match high_water {
            Some(hw) if !self.has_version_above(file, hw) => match self.version_point(file, hw) {
                Some(version) if !version.archived => Some(Head {
                    number: version.number,
                    content_hash: version.hash.0,
                }),
                _ => self
                    .version_rows(file)
                    .into_iter()
                    .rev()
                    .find(|(version, _)| !version.archived)
                    .map(|(version, _)| Head {
                        number: version.number,
                        content_hash: version.hash.0,
                    }),
            },
            None if !self.has_any_version(file) => None,
            _ => self
                .version_rows(file)
                .into_iter()
                .rev()
                .find(|(version, _)| !version.archived)
                .map(|(version, _)| Head {
                    number: version.number,
                    content_hash: version.hash.0,
                }),
        };
        Numbering { row, high_water, head }
    }

    /// Where bytes of this hash stand among the versions of `file` (none: a file this act makes).
    fn place(&self, file: Option<Id>, numbering: &Numbering, fork_from: Option<u64>, hash: &BlobHash) -> Result<Placement, Refusal> {
        let placed = place_version(numbering.head.as_ref(), numbering.high_water, fork_from, &hash.0, |number| {
            file.is_some_and(|file| self.version_point(file, number).is_some())
        });
        placed.map_err(|why| refuse(words::VERSION_REFUSED, format!("the version was not placed ({why:?})")))
    }

    /// One more version of a file, of bytes in hand: they are staged only when they are a new version.
    fn add_version(&self, target: Target, name: &str, media_type: &str, bytes: &[u8], fork_from: Option<u64>, made_from: Option<VersionAsked>) -> Result<(Uploaded, Batch), Refusal> {
        self.add_version_of(target, name, media_type, VersionBytes::Whole(bytes), fork_from, made_from)
    }

    /// One more version of a file, of bytes this act staged by finishing an upload.
    fn add_staged_version(&self, target: Target, name: &str, media_type: &str, staged: &BlobUploadFinished, fork_from: Option<u64>, made_from: Option<VersionAsked>) -> Result<(Uploaded, Batch), Refusal> {
        self.add_version_of(target, name, media_type, VersionBytes::Staged { hash: staged.hash, length: staged.bytes }, fork_from, made_from)
    }

    /// One more version of a file: the number is above every number ever given (the numbering row), the bytes are
    /// bound to the version's row, and both rows name the file as their source, so they are read by its readers
    /// and go with it. A version made from another artifact names that artifact too: a copy goes with its original.
    fn add_version_of(&self, target: Target, name: &str, media_type: &str, bytes: VersionBytes<'_>, fork_from: Option<u64>, made_from: Option<VersionAsked>) -> Result<(Uploaded, Batch), Refusal> {
        self.check_presentation(name, media_type)?;
        let memory = self.core.memory();
        let (wcx, source) = self.writer();
        let from_artifact: Vec<RowKey> =
            made_from.iter().map(|from| from.artifact.clone()).collect();
        let (file, place, batch) = match target {
            Target::New { origin, place } => {
                let new = NewEntity {
                    origin,
                    place,
                    label: name.to_owned(),
                    fields: Default::default(),
                    level: level::PRIVATE,
                    document: None,
                    source,
                    written_from: from_artifact,
                };
                let (EntityId(file), batch) =
                    memory.put_entity(self.view, self.kind(&kinds::FILE), &wcx, new)?;
                // A file that stands (the artifact was exported before) is not written again: the rows written
                // from it keep the file as they read it.
                let stands = self.view.get(&numbering_key(file)).is_some();
                (file, place, if stands { Batch::new() } else { batch })
            }
            Target::Standing(file) => (file, self.standing_file(file)?.place, Batch::new()),
        };
        let (hash, length) = match bytes {
            VersionBytes::Whole(bytes) => (BlobHash::of(bytes), bytes.len() as u64),
            VersionBytes::Staged { hash, length } => (hash, length),
        };
        let numbering = self.numbering(file);
        let (number, before) = match self.place(Some(file), &numbering, fork_from, &hash)? {
            Placement::SameAsHead { number } => return Ok((Uploaded { file, version: number, hash, bytes: length, new_version: false }, Batch::new())),
            Placement::Next { number, parent } => (number, parent),
        };
        if let VersionBytes::Whole(bytes) = bytes {
            self.core.stage_blob(bytes)?;
        }
        let unreadable = |_| refuse(words::UNREADABLE, "a row of this pack does not take its form");
        let key = version_key(file, number);
        let version = VersionRow { number, hash, bytes: length, before, made_from, name: name.to_owned(), media_type: media_type.to_owned(), archived: false };
        let sources = self.version_sources(file, &version);
        let beside = memory.put_table_row_in_batch(self.view, self.kind(&kinds::VERSION), &wcx, Draft::in_form(key.clone(), kinds::VERSION, place, &version).map_err(unreadable)?, &sources, &batch)?;
        let batch = batch.and(beside);
        let counted = Draft::in_form(numbering_key(file), kinds::NUMBERING, place, &NumberingRow { high_water: number }).map_err(unreadable)?;
        let beside = memory.put_table_row_in_batch(self.view, self.kind(&kinds::NUMBERING), &wcx, counted, &[file_key(file)], &batch)?;
        // Two uploads that read the same numbering do not both land: the second is refused stale and runs again.
        let expected = numbering
            .row
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let batch = batch
            .and(beside)
            .expect(numbering_key(file), expected)
            .use_blob(key, hash);
        Ok((
            Uploaded {
                file,
                version: number,
                hash,
                bytes: length,
                new_version: true,
            },
            batch,
        ))
    }

    /// The rows a version's row is written from: its file, and what it is a copy of (the one version it was made
    /// from, where that is a row this act is shown; else the artifact it was made from).
    fn version_sources(&self, file: Id, version: &VersionRow) -> Vec<RowKey> {
        let copied = version.made_from.iter().map(|from| self.view.get(&from.artifact).map_or_else(|| from.artifact.clone(), |row| self.hangs_on(&from.artifact, &row, from.version)));
        [file_key(file)].into_iter().chain(copied).collect()
    }

    /// `artifacts.version.archive` and `artifacts.version.restore`: the version's row stays, with its bytes.
    pub(super) fn set_archived(&self, named: FileVersion, archived: bool) -> Result<Answer, Refusal> {
        let file = self.artifact(&file_key(named.file)).ok().filter(is_file).ok_or_else(|| refuse(words::NO_SUCH_ARTIFACT, "no file with that id is shown to this act at its place"))?;
        let key = version_key(named.file, named.version);
        let no_version = || refuse(words::NO_SUCH_VERSION, "the file has no version of that number");
        let row = self.view.get(&key).ok_or_else(no_version)?;
        let mut version: VersionRow = row.read_in_form().map_err(|_| no_version())?;
        if version.archived == archived {
            return Ok(done(&named, Batch::new()));
        }
        version.archived = archived;
        let sources = self.version_sources(named.file, &version);
        let draft = Draft::in_form(key.clone(), kinds::VERSION, file.place, &version).map_err(|_| no_version())?;
        let batch = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::VERSION), &self.writer().0, draft, &sources, &Batch::new())?;
        Ok(done(&named, batch.expect(key, Expected::Version(row.version()))))
    }

    // The port `artifacts.kind`, filled for plain files. Every entry is a read: it may run twice.

    /// The plain file a request of the port names, as this entry's act is shown it.
    pub(super) fn asked_file(&self, artifact: &RowKey) -> Result<Id, Refusal> {
        let row = self.artifact(artifact)?;
        file_of(artifact).filter(|_| is_file(&row)).ok_or_else(|| refuse(words::NO_SUCH_ARTIFACT, "the artifact is no plain file of this pack"))
    }

    /// One version of a plain file with its bytes, whole.
    fn bytes_of(&self, artifact: &RowKey, number: u64) -> Result<(VersionRow, Vec<u8>), Refusal> {
        let file = self.asked_file(artifact)?;
        let (version, _) = self.version_named(file, Some(number))?;
        let bytes = self.core.read_blob(self.view, &version_key(file, number), &version.hash, ByteRange { from: 0, len: version.bytes })?;
        Ok((version, bytes))
    }

    pub(super) fn fill_versions(&self, asked: ArtifactAsked) -> Result<Answer, Refusal> {
        let file = self.asked_file(&asked.artifact)?;
        let versions: Vec<VersionSeen> = self.version_rows(file).into_iter().map(|(version, row)| seen(version, &row)).collect();
        Ok(done(&versions, Batch::new()))
    }

    /// The units of a plain text: its lines, each with its span. A file that is no text has no unit.
    pub(super) fn fill_units(&self, asked: VersionAsked) -> Result<Answer, Refusal> {
        let (version, bytes) = self.bytes_of(&asked.artifact, asked.version)?;
        let units = if is_text_media_type(&version.media_type) { text_units(&bytes).unwrap_or_default() } else { Vec::new() };
        let units: Vec<Unit> = units.into_iter().map(|(span, text)| Unit { locator: span_of(span), text }).collect();
        Ok(done(&units, Batch::new()))
    }

    /// A span of a plain text carried from one version to another by the edits between them, or detached with its
    /// words and the places where exactly those words stand. A file that is no text holds a locator only while its
    /// bytes are the same.
    pub(super) fn fill_carry(&self, asked: CarryAsked) -> Result<Answer, Refusal> {
        let (from, before) = self.bytes_of(&asked.artifact, asked.from)?;
        let (to, after) = self.bytes_of(&asked.artifact, asked.to)?;
        let is_text = |version: &VersionRow, bytes: &[u8]| is_text_media_type(&version.media_type) && decoded(bytes).is_some();
        let carried = if is_text(&from, &before) && is_text(&to, &after) {
            let span: TextSpan = super::decode(&asked.locator, "the locator of a plain text")?;
            let old = CharSpan { start: span.start, end: span.end };
            let over = |CarryRefused::OverDiffUnitsCeiling { ceiling }| refuse(words::OVER_CEILING, format!("the two versions differ in more than {ceiling} units (the ceiling DIFF_UNITS_CEILING)"));
            match carry_text_span(&before, &after, old).map_err(over)? {
                Some(new) if new == old => Carried::Kept,
                Some(new) => Carried::Moved { locator: span_of(new) },
                None => {
                    let text = text_span(&before, old);
                    let offers = text.as_deref().map_or_else(Vec::new, |words| find_in_text(&after, words, asked.max_offers as usize));
                    Carried::Detached { text, offers: offers.into_iter().map(span_of).collect() }
                }
            }
        } else if from.hash == to.hash {
            Carried::Kept
        } else {
            Carried::Detached { text: None, offers: Vec::new() }
        };
        Ok(done(&carried, Batch::new()))
    }

    pub(super) fn fill_file(&self, asked: VersionAsked) -> Result<Answer, Refusal> {
        let (version, bytes) = self.bytes_of(&asked.artifact, asked.version)?;
        Ok(done(&FileMade { name: version.name, media_type: version.media_type, bytes }, Batch::new()))
    }

    pub(super) fn fill_pin(&self, asked: VersionAsked) -> Result<Answer, Refusal> {
        let file = self.asked_file(&asked.artifact)?;
        let (version, _) = self.version_named(file, Some(asked.version))?;
        Ok(done(&Pinned::File { hash: version.hash, bytes: version.bytes }, Batch::new()))
    }
}

fn manifest_key(file: Id, version: u64) -> RowKey {
    super::under(
        kinds::MANIFEST,
        &file_key(file),
        &[b"/v/", &version.to_be_bytes()],
    )
}

impl Act<'_> {
    pub(super) fn manifest(
        &self,
        file: Id,
        version: u64,
    ) -> Result<Arc<RevisionManifest>, Refusal> {
        let row = self
            .view
            .get(&manifest_key(file, version))
            .ok_or_else(|| refuse(words::NO_SUCH_VERSION, "no such page revision"))?;
        let body_hash = BlobHash::of(&row.body);
        if let Some(cached) = self.body.cached_manifest(&body_hash) {
            return (cached.file == file && cached.version == version)
                .then_some(cached)
                .ok_or_else(|| refuse(words::NO_SUCH_VERSION, "no such page revision"));
        }
        let manifest = row
            .read_in_form::<RevisionManifest>()
            .ok()
            .filter(|m| m.file == file && m.version == version)
            .ok_or_else(|| refuse(words::NO_SUCH_VERSION, "no such page revision"))?;
        Ok(self.body.cache_manifest(body_hash, manifest))
    }

    // Archiving a revision does not turn a page into an ordinary upload target.
    fn has_page_manifest(&self, file: Id) -> bool {
        self.version_rows(file).iter().any(|(version, row)| {
            row.place.is_inside(&self.cx.place) && self.manifest(file, version.number).is_ok()
        })
    }

    pub(super) fn revision(&self, named: FileVersion) -> Result<Answer, Refusal> {
        self.asked_file(&file_key(named.file))?;
        self.version_named(named.file, Some(named.version))?;
        let manifest = self.manifest(named.file, named.version)?;
        Ok(done(&*manifest, Batch::new()))
    }

    fn head_manifest(&self, file: Id) -> Result<Arc<RevisionManifest>, Refusal> {
        let (head, _) = self.version_named(file, None)?;
        self.manifest(file, head.number)
    }

    /// Desk and Live Draft reads follow the head, even during an edit.
    pub(super) fn page_head_version(&self, file: Id) -> Result<VersionRow, Refusal> {
        self.asked_file(&file_key(file))?;
        let (head, _) = self.version_named(file, None)?;
        self.manifest(file, head.number)?;
        Ok(head)
    }

    /// Preview follows the newest clean revision still available to read.
    /// Probes backward from `high_water` in O(1) point gets before falling back to a full scan.
    pub(super) fn page_latest_clean_version(&self, file: Id) -> Result<VersionRow, Refusal> {
        self.asked_file(&file_key(file))?;
        if let Some(hw) = self
            .view
            .get(&numbering_key(file))
            .and_then(|row| row.read_in_form::<NumberingRow>().ok())
            .map(|row| row.high_water)
            && !self.has_version_above(file, hw)
        {
            let floor = hw.saturating_sub(7);
            for number in (floor..=hw).rev() {
                if let Some(version) = self.version_point(file, number)
                    && !version.archived
                    && self
                        .manifest(file, number)
                        .is_ok_and(|manifest| manifest.clean)
                {
                    return Ok(version);
                }
            }
            if floor == 0 {
                return Err(refuse(
                    words::NOT_PUBLISHED,
                    "no clean page revision is available",
                ));
            }
        }
        self.version_rows(file)
            .into_iter()
            .rev()
            .filter(|(version, _)| !version.archived)
            .find(|(version, _)| {
                self.manifest(file, version.number)
                    .is_ok_and(|manifest| manifest.clean)
            })
            .map(|(version, _)| version)
            .ok_or_else(|| refuse(words::NOT_PUBLISHED, "no clean page revision is available"))
    }

    /// Edits, reviews and share creation stand at the file's own place.
    pub(super) fn page_head(&self, file: Id) -> Result<Arc<RevisionManifest>, Refusal> {
        let row = self.artifact(&file_key(file))?;
        if !is_file(&row) || row.place != self.cx.place {
            return Err(refuse(words::NO_SUCH_ARTIFACT, "no page at this place"));
        }
        self.head_manifest(file)
    }

    /// Pin both the high-water row and the standing of the reviewed version at commit.
    pub(super) fn review_fence(&self, basis: ReviewBasis) -> Result<Batch, Refusal> {
        let mut batch = Batch::new();
        for key in [
            numbering_key(basis.file),
            version_key(basis.file, basis.version),
        ] {
            let row = self
                .view
                .get(&key)
                .ok_or_else(|| refuse(words::STALE_REVIEW, "the reviewed version is gone"))?;
            batch = batch.expect(key, Expected::Version(row.version()));
        }
        Ok(batch)
    }

    fn check_blocks(&self, asked: &Revise) -> Result<(), Refusal> {
        use std::collections::BTreeSet;
        if asked.blocks.len() > crate::block_pairing::BLOCKS_CEILING {
            return Err(refuse(words::OVER_CEILING, "too many page blocks"));
        }
        let mut ids = BTreeSet::new();
        if asked
            .blocks
            .iter()
            .any(|b| b.id.is_empty() || !ids.insert(&b.id))
        {
            return Err(refuse(
                words::FORM_REFUSED,
                "each block needs a unique address",
            ));
        }
        let mut sources = BTreeSet::new();
        let mut prior_blocks: HashMap<u64, HashSet<String>> = HashMap::new();
        for hint in &asked.replacements {
            let Some(prev) = &asked.previous else {
                return Err(refuse(
                    words::FORM_REFUSED,
                    "the first revision replaces nothing",
                ));
            };
            if !ids.contains(&hint.target_block)
                || !sources.insert((hint.original_revision, &hint.original_block))
                || hint.original_revision > prev.version
            {
                return Err(refuse(
                    words::FORM_REFUSED,
                    "a replacement must name one real pair",
                ));
            }
            let block_ids = match prior_blocks.entry(hint.original_revision) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let manifest = self.manifest(prev.file, hint.original_revision)?;
                    e.insert(manifest.blocks.iter().map(|b| b.id.clone()).collect())
                }
            };
            if !block_ids.contains(&hint.original_block) {
                return Err(refuse(
                    words::FORM_REFUSED,
                    "a replacement must name one real pair",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn revise(&self, asked: Revise) -> Result<Answer, Refusal> {
        let prior = asked
            .previous
            .as_ref()
            .map(|prev| self.page_head(prev.file))
            .transpose()?;
        if prior.as_ref().map(|m| m.version) != asked.previous.as_ref().map(|v| v.version) {
            return Err(refuse(
                words::VERSION_REFUSED,
                "the page changed since this edit began",
            ));
        }
        self.check_blocks(&asked)?;
        let target = match &prior {
            Some(m) => Target::Standing(m.file),
            None => Target::New {
                origin: self.cx.act.to_stored().to_vec(),
                place: self.cx.place,
            },
        };
        let export = asked
            .blocks
            .iter()
            .map(|b| b.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        // Name the parent even when the export bytes did not change: build inputs,
        // block addresses, cleanliness or meaning can differ independently of them.
        let (up, batch) = self.add_version(
            target,
            &asked.name,
            "text/plain",
            export.as_bytes(),
            prior.as_ref().map(|m| m.version),
            None,
        )?;
        let semantic_revision = prior
            .filter(|m| m.meaning_hash == asked.meaning_hash)
            .map_or(up.version, |m| m.semantic_revision);
        let manifest = RevisionManifest {
            file: up.file,
            version: up.version,
            producer: self.cx.actor.id,
            code_digest: asked.code_digest,
            schema_digest: asked.schema_digest,
            export_digest: up.hash,
            display_hash: BlobHash::of(&encode(&asked.blocks)),
            blocks: asked.blocks,
            replacements: asked.replacements,
            clean: asked.clean,
            meaning_hash: asked.meaning_hash,
            semantic_revision,
        };
        let carry = self.carry_report(&manifest)?;
        let word = if carry.ambiguous.is_empty() && carry.detached.is_empty() {
            receipts::REVISED
        } else {
            receipts::UNRESOLVED
        };
        let batch = self.derivative(
            manifest_key(up.file, up.version),
            &manifest,
            &[version_key(up.file, up.version)],
            batch,
            None,
        )?;
        Ok(done(&Revised { manifest, carry }, batch).ending_in(word))
    }
}

/// Maps a Gate expected-length mismatch (`gate.large_bytes_use_refused`) to `artifacts.form_refused`,
/// leaving `gate.no_such_large_bytes` (404), `gate.large_bytes_over_bound` (413), and store refusals intact.
fn map_upload_expect_refusal(refusal: Refusal) -> Refusal {
    if refusal.word.as_str() == "gate.large_bytes_use_refused" {
        refuse(words::FORM_REFUSED, refusal.why)
    } else {
        refusal
    }
}
