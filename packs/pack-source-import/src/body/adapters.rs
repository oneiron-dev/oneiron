// PORTED FROM crates/oneiron/src/ingest/registry.rs @ fc850abbb26 (which reader reads which source: here one function for each format)
//! The shipped adapters: the bytes of one upload in, the items of the source out. Values in, values out: no row,
//! no call of the core. Every decoder is one of the pure modules; an adapter names its ceilings and gives each
//! item the source's own id of it.

use super::refuse;
use crate::archive_precheck::{
    ArchiveBounds, ArchiveRefusal, CheckedArchive, CheckedEntry, EntryReader, SkipReason,
    check_archive,
};
use crate::forms::{Format, LeftOutWhy, NotLanded, Turn};
use crate::history::slack::{self, SlackExport, SlackExportFile};
use crate::history::{self, HistoryConversation, HistoryRole};
pub(crate) use crate::normalized::DECODED_BYTES_CEILING;
use crate::normalized::lean_corpus::{archive_path, is_lean_module};
use crate::normalized::{
    AgUiSource, AntigravitySource, DocsExport, ExportSource, IngestSource, JsonlTranscriptSource,
    MeetingTranscriptSource, NormalizedIngestBatch, ParsedTranscriptTurn, ProviderSource,
    ProviderWire, TranscriptParse, cut_lean_module, parse_file_drop_transcript,
};
use crate::note_markdown::{Link, frontmatter, split_frontmatter, wikilinks_bounded};
use crate::{keys, pdf, words};
use core_pack_api::ContentHash;
use core_pack_api::base::register::Refusal;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

/// Ceilings on the number of folders an archive path may nest and its length in bytes.
pub const PATH_DEPTH_CEILING: usize = 64;
pub const PATH_BYTES_CEILING: usize = 1024;
/// A ceiling on the items one export may hold.
pub const ITEMS_CEILING: usize = 1 << 20;

/// The bounds in force for one run (`import.parse.bounds`, `import.archive.entries_ask`): the largest number there is
/// where nobody has set one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    pub note_bytes: usize,
    pub record_bytes: usize,
    pub hook_log_bytes: usize,
    pub title_bytes: usize,
    pub archive_entries: u64,
}

/// One item a source gave: its own id, a title, the text of its document and its original bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Given {
    pub own_id: String,
    pub ordinal: u32,
    pub title: String,
    pub text: String,
    pub original: Vec<u8>,
    pub of_turns: bool,
    pub lean_module: bool,
    /// The hash a filler listed for it.
    pub listed: Option<ContentHash>,
    /// The model of each turn whose source states one, by the turn's place: the run keeps them in the side list.
    pub models: Vec<(u32, String)>,
    pub note_type: Option<String>,
    pub wikilinks: Vec<Link>,
    /// Its tags: its front matter's, its host's, and its source's rules' once the run has routed it.
    pub tags: Vec<String>,
    /// The project it is routed to, by name.
    pub project: Option<String>,
    /// The SHA-256 of the file it was read from, where a host's folder delta gave one.
    pub sha256: Option<[u8; 32]>,
    /// The number of a rolling draft: the item is its family, and the highest number stands.
    pub draft: Option<u32>,
    /// The draft that stood is gone from the folder: this lower one takes its place.
    pub draft_falls: bool,
    /// Its kind is one whose pages are not cut into chunks: it stays one document, found by its words.
    pub no_chunks: bool,
    /// A rule set named its kind, tags and project: they are part of what the source gave for it, so a change of
    /// the rules lands it again.
    pub routed: bool,
}

impl Given {
    pub(super) fn document(
        own_id: String,
        ordinal: u32,
        title: String,
        text: String,
        original: Vec<u8>,
    ) -> Self {
        Self {
            own_id,
            ordinal,
            title,
            text,
            original,
            of_turns: false,
            lean_module: false,
            listed: None,
            models: Vec::new(),
            note_type: None,
            wikilinks: Vec::new(),
            tags: Vec::new(),
            project: None,
            sha256: None,
            draft: None,
            draft_falls: false,
            no_chunks: false,
            routed: false,
        }
    }

    /// True for a page that is cut into chunks: a plain document (turns are found by their turns, a Lean module
    /// by its declarations) of a kind that is.
    pub(super) fn chunked(&self) -> bool {
        !self.of_turns && !self.lean_module && !self.no_chunks
    }

    fn plain_text(own_id: String, ordinal: u32, title: String, text: String) -> Self {
        let original = text.as_bytes().to_vec();
        Self::document(own_id, ordinal, title, text, original)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gathered {
    pub items: Vec<Given>,
    /// Items the source gave that were not read: the source's own id, its place in the source's order, and why.
    pub left_out: Vec<(String, u32, LeftOutWhy)>,
    /// False when the source could not be read to its end.
    pub complete: bool,
    /// A filler's dry run: the source's id and listing position for each item a run would read.
    pub unread: Vec<(String, u32)>,
    /// The own ids of the items whose SOURCE names their readers (a conversation's own sharing, the `readers` a
    /// filler hands with an item): carried with the items, and decided by the run.
    pub names_readers: BTreeSet<String>,
    /// What a history's decoder saw and did not keep, summed over its conversations: the run's answer says it.
    pub not_landed: NotLanded,
    /// Tool calls found in a history, by item id: the turn's position and the tool's name.
    /// The run lands each as an inert row only when `import.tools.land` is on.
    pub found_calls: BTreeMap<String, Vec<(u32, String)>>,
    /// An archive whose items are read from several of its entries (a Slack export): by an item's own id, the
    /// entries its words were read from. Empty where an item is the entry of its own name (a text folder).
    pub read_from: BTreeMap<String, BTreeSet<String>>,
    /// The entries that gave an item words AND hold bytes the decoder counted and did not land.
    pub woven: BTreeSet<String>,
}

/// A ceiling in code on the found calls kept for one document (the rest stay counted in the run's answer).
pub const FOUND_CALLS_CEILING: usize = 1 << 16;

/// The text of a document made from turns: one paragraph for each turn, the speaker and the stated time first.
pub(crate) fn turns_text(turns: &[Turn]) -> String {
    let line = |turn: &Turn| match turn.at_ms {
        Some(at) => format!("{} [{at}]: {}", turn.speaker, turn.text),
        None => format!("{}: {}", turn.speaker, turn.text),
    };
    turns.iter().map(line).collect::<Vec<_>>().join("\n\n")
}

/// A turn as a document's original bytes hold it: the speaker, the time and the words, no more. The model and the
/// segment id stay out, so a history landed before this form had them keeps its bytes and its version.
#[derive(PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredTurn<'a> {
    pub speaker: Cow<'a, str>,
    pub at_ms: Option<i64>,
    pub text: Cow<'a, str>,
}

pub(super) fn stored_turns(original: &[u8]) -> Result<Vec<StoredTurn<'_>>, Refusal> {
    postcard::from_bytes(original)
        .or_else(|_| refuse(words::NO_SUCH_DOCUMENT, "the document's turns do not read"))
}

pub(super) fn restore_turns<'a>(
    stored: impl IntoIterator<Item = StoredTurn<'a>>,
    page: &str,
    models: Vec<(String, String)>,
) -> Vec<Turn> {
    let mut models: BTreeMap<_, _> = models.into_iter().collect();
    stored
        .into_iter()
        .enumerate()
        .map(|(n, turn)| {
            let segment = super::turn_segment(page, n as u32);
            Turn {
                speaker: turn.speaker.into_owned(),
                at_ms: turn.at_ms,
                text: turn.text.into_owned(),
                model: models.remove(&segment),
                segment,
            }
        })
        .collect()
}

pub(crate) fn given_turns(own_id: String, ordinal: u32, title: String, turns: &[Turn]) -> Given {
    let stored: Vec<StoredTurn> = turns
        .iter()
        .map(|turn| StoredTurn {
            speaker: Cow::Borrowed(&turn.speaker),
            at_ms: turn.at_ms,
            text: Cow::Borrowed(&turn.text),
        })
        .collect();
    let models = turns
        .iter()
        .enumerate()
        .filter_map(|(n, turn)| Some((n as u32, turn.model.clone()?)))
        .collect();
    let original = postcard::to_allocvec(&stored).expect("turns encode: plain data");
    Given {
        of_turns: true,
        models,
        ..Given::document(own_id, ordinal, title, turns_text(turns), original)
    }
}

/// A title of at most `max` bytes, cut at a character.
pub(crate) fn cut(title: &str, max: usize) -> String {
    let mut end = title.len().min(max);
    while !title.is_char_boundary(end) {
        end -= 1;
    }
    title[..end].trim().to_owned()
}

/// The archive check, before a byte is inflated; its refusals as this pack's words. An archive that holds a link,
/// a device, a pipe or a socket is unsafe as a whole; an entry whose path leaves the archive is skipped and listed.
pub(crate) fn checked(
    bytes: &[u8],
    max_entries: u64,
) -> Result<CheckedArchive<Cursor<&[u8]>>, Refusal> {
    let checked =
        check_archive(Cursor::new(bytes), ArchiveBounds { max_entries }).or_else(|refusal| {
            match refusal {
                ArchiveRefusal::NotAZip => {
                    refuse(words::NOT_AN_ARCHIVE, "the bytes are not a zip archive")
                }
                ArchiveRefusal::TooManyEntries { declared, cap } => refuse(
                    words::ARCHIVE_ENTRIES_OVER,
                    format!(
                        "the archive declares {declared} entries; {} is {cap}",
                        keys::ARCHIVE_ENTRIES_ASK
                    ),
                ),
                ArchiveRefusal::DuplicateName { .. }
                | ArchiveRefusal::OverlappingEntries { .. }
                | ArchiveRefusal::EntryRunsIntoDirectory { .. } => refuse(
                    words::UNSAFE_ARCHIVE,
                    "the archive names an entry twice or its entries overlap",
                ),
                ArchiveRefusal::WrongMagic { .. }
                | ArchiveRefusal::PastBound { .. }
                | ArchiveRefusal::Unreadable { .. } => refuse(
                    words::EXPORT_UNREADABLE,
                    "the archive's list of entries does not read",
                ),
            }
        })?;
    if checked.skipped().iter().any(|skipped| {
        matches!(
            skipped.reason,
            SkipReason::SymbolicLink | SkipReason::SpecialFile
        )
    }) {
        return refuse(
            words::UNSAFE_ARCHIVE,
            "the archive holds a link, a device, a pipe or a socket: nothing of it is read",
        );
    }
    Ok(checked)
}

/// The items of one upload, read as `format`.
pub(crate) fn gather(
    format: Format,
    bytes: &[u8],
    stem: Option<&str>,
    bounds: &Bounds,
) -> Result<Gathered, Refusal> {
    let gathered = match format {
        Format::TextFolder => text_folder(bytes, bounds)?,
        Format::FolderDelta => {
            return refuse(
                words::NOT_A_FOLDER_SOURCE,
                "a folder a host watches hands no upload: its files come by `import.folder.delta`",
            );
        }
        Format::LeanCorpusArchive => lean_corpus_archive(bytes, bounds)?,
        Format::Pdf => {
            let text = pdf::extract(bytes, bounds.note_bytes).map_err(|error| match error {
                pdf::Error::Unreadable => {
                    Refusal::new(words::INPUT_UNREADABLE, "the PDF does not read")
                }
                pdf::Error::OverLimit => {
                    Refusal::new(words::OVER_CEILING, "the PDF exceeds its bounds")
                }
                pdf::Error::Empty => Refusal::new(words::INPUT_UNREADABLE, "the PDF has no text"),
            })?;
            single_document(stem.unwrap_or("pdf"), text, bytes, bounds)
        }
        Format::AgUiEvents => normalized(&AgUiSource, bytes, stem, bounds)?,
        Format::Export(layout) => {
            let source = ExportSource {
                source_id: "export",
                layout,
            };
            let input = text_of(bytes, bounds.record_bytes)?;
            let (parsed, skipped) = source
                .parse_with_skips(input, 0)
                .map_err(unreadable_format)?;
            let mut gathered = batch_documents(parsed.normalized, input, stem, bounds);
            count_skips(&mut gathered.not_landed, &skipped);
            gathered.complete = gathered.not_landed == NotLanded::default();
            gathered
        }
        Format::Transcript => transcript(
            text_of(bytes, bounds.note_bytes)?,
            stem.unwrap_or("transcript"),
            bounds,
        )?,
        Format::OpenaiConversation => {
            normalized(&ProviderSource(ProviderWire::Openai), bytes, stem, bounds)?
        }
        Format::AnthropicConversation => normalized(
            &ProviderSource(ProviderWire::Anthropic),
            bytes,
            stem,
            bounds,
        )?,
        Format::GeminiConversation => {
            normalized(&ProviderSource(ProviderWire::Gemini), bytes, stem, bounds)?
        }
        Format::JsonlTranscript => normalized(&JsonlTranscriptSource, bytes, stem, bounds)?,
        Format::MeetingTranscript => normalized(&MeetingTranscriptSource, bytes, stem, bounds)?,
        Format::DocsExport => docs_export(bytes, bounds)?,
        Format::SlackExport => slack_export(bytes, stem, bounds)?,
        Format::AntigravityLog => antigravity(bytes, stem, bounds)?,
        Format::ChatgptExport
        | Format::ClaudeExport
        | Format::ClaudeCodeLog
        | Format::CodexRollout
        | Format::HookTranscript => history(format, bytes, stem, bounds)?,
    };
    check_item_count(gathered.items.len() + gathered.left_out.len())?;
    Ok(gathered)
}

fn check_item_count(count: usize) -> Result<(), Refusal> {
    if count > ITEMS_CEILING {
        return refuse(
            words::OVER_CEILING,
            format!("one export holds at most {ITEMS_CEILING} items (the ceiling of one run)"),
        );
    }
    Ok(())
}

fn single_document(id: &str, text: String, original: &[u8], bounds: &Bounds) -> Gathered {
    Gathered {
        items: vec![Given::document(
            id.to_owned(),
            0,
            cut(id, bounds.title_bytes),
            text,
            original.to_vec(),
        )],
        complete: true,
        ..Gathered::default()
    }
}

fn text_of(bytes: &[u8], max: usize) -> Result<&str, Refusal> {
    if bytes.len() > max {
        return refuse(
            words::EXPORT_UNREADABLE,
            format!(
                "the file has {} bytes; its bound in {} is {max}",
                bytes.len(),
                keys::PARSE_BOUNDS
            ),
        );
    }
    std::str::from_utf8(bytes)
        .or_else(|_| refuse(words::EXPORT_UNREADABLE, "the file is not UTF-8 text"))
}

/// One entry read under the bound in force, and never past what the ceiling on the sum (`decoded` so far) leaves: with
/// no bound set, one entry that inflates without end stops there, as many entries do.
pub(crate) fn entry_of(
    archive: &mut CheckedArchive<Cursor<&[u8]>>,
    at: usize,
    reader: EntryReader,
    bound: usize,
    decoded: &mut u64,
) -> Result<Result<Vec<u8>, ArchiveRefusal>, Refusal> {
    let (bound, left) = (bound as u64, DECODED_BYTES_CEILING.saturating_sub(*decoded));
    let read = archive.read_entry(at, reader, bound.min(left));
    if left < bound && matches!(read, Err(ArchiveRefusal::PastBound { .. })) {
        return refuse(
            words::OVER_CEILING,
            format!(
                "the files read from one archive have at most {DECODED_BYTES_CEILING} bytes in all"
            ),
        );
    }
    *decoded += read.as_ref().map_or(0, |read| read.len() as u64);
    Ok(read)
}

fn check_path(path: &str) -> Result<(), Refusal> {
    if path.len() > PATH_BYTES_CEILING
        || std::path::Path::new(path).components().count() > PATH_DEPTH_CEILING
    {
        return refuse(
            words::OVER_CEILING,
            format!(
                "a path in an archive nests at most {PATH_DEPTH_CEILING} folders and has at most {PATH_BYTES_CEILING} bytes"
            ),
        );
    }
    Ok(())
}

/// All regular files share one namespace and one ordinal order, including those left out.
fn lean_entries(entries: &[CheckedEntry]) -> Result<BTreeMap<String, usize>, Refusal> {
    let mut ordered = BTreeMap::new();
    for (at, entry) in entries.iter().enumerate() {
        let Some(path) = archive_path(&entry.path) else {
            return refuse(words::UNSAFE_ARCHIVE, "the path leaves the archive");
        };
        check_path(&path)?;
        if entry.directory {
            continue;
        }
        if ordered.insert(path, at).is_some() {
            return refuse(words::UNSAFE_ARCHIVE, "two files have the same path");
        }
        check_item_count(ordered.len())?;
    }
    Ok(ordered)
}

/// A standing source retracts absent modules, so no partial tree may reach the ledger.
fn lean_corpus_archive(bytes: &[u8], bounds: &Bounds) -> Result<Gathered, Refusal> {
    let mut archive = checked(bytes, bounds.archive_entries)?;
    if !archive.skipped().is_empty() {
        return refuse(words::UNSAFE_ARCHIVE, "a path leaves the archive");
    }
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    let mut decoded = 0;
    let entries = lean_entries(archive.entries())?;
    for (ordinal, (own_id, at)) in entries.into_iter().enumerate() {
        let ordinal = ordinal as u32;
        if !is_lean_module(&own_id) {
            gathered
                .left_out
                .push((own_id, ordinal, LeftOutWhy::NotRead));
            continue;
        }
        let read = entry_of(
            &mut archive,
            at,
            EntryReader::Text,
            bounds.note_bytes,
            &mut decoded,
        )?
        .map_err(|why| match why {
            ArchiveRefusal::PastBound { .. } => {
                Refusal::new(words::OVER_CEILING, "a Lean module exceeds note_bytes")
            }
            _ => Refusal::new(words::EXPORT_UNREADABLE, "a Lean module does not read"),
        })?;
        let text = String::from_utf8(read)
            .map_err(|_| Refusal::new(words::EXPORT_UNREADABLE, "a Lean module is not UTF-8"))?;
        cut_lean_module("import", &own_id, &text).map_err(unreadable_format)?;
        if text.trim().is_empty() {
            gathered.left_out.push((own_id, ordinal, LeftOutWhy::Empty));
            continue;
        }
        let raw = archive.entries()[at].path.to_string_lossy();
        if own_id != raw {
            gathered
                .read_from
                .insert(own_id.clone(), [raw.into_owned()].into());
        }
        let title = cut(&own_id, bounds.title_bytes);
        gathered.items.push(Given {
            lean_module: true,
            ..Given::plain_text(own_id, ordinal, title, text)
        });
    }
    if gathered.items.is_empty() {
        return refuse(
            words::EXPORT_UNREADABLE,
            "the archive holds no .lean modules",
        );
    }
    Ok(gathered)
}

/// A folder of text files as a zip archive: one document for each `.txt`, `.md` or `.markdown` file, keyed by its
/// path. A file past `note_bytes` where that is set, one that is not UTF-8 and one of another kind are left out, each
/// with its reason.
fn text_folder(bytes: &[u8], bounds: &Bounds) -> Result<Gathered, Refusal> {
    let mut archive = checked(bytes, bounds.archive_entries)?;
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    let mut ordinal = 0u32;
    for skipped in archive.skipped() {
        gathered.left_out.push((
            skipped.name.clone(),
            ordinal,
            LeftOutWhy::SkippedByArchiveCheck,
        ));
        ordinal += 1;
    }
    let entries: Vec<_> = archive
        .entries()
        .iter()
        .map(|entry| (entry.path.clone(), entry.directory))
        .collect();
    let mut decoded = 0u64;
    for (at, (path, directory)) in entries.into_iter().enumerate() {
        if directory {
            continue;
        }
        let own_id = path.to_string_lossy().into_owned();
        check_path(&own_id)?;
        let this = ordinal;
        ordinal += 1;
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !["txt", "md", "markdown"].contains(&extension.as_str()) {
            gathered.left_out.push((own_id, this, LeftOutWhy::NotRead));
            continue;
        }
        let read = match entry_of(
            &mut archive,
            at,
            EntryReader::Text,
            bounds.note_bytes,
            &mut decoded,
        )? {
            Ok(read) => read,
            Err(ArchiveRefusal::PastBound { .. }) => {
                gathered
                    .left_out
                    .push((own_id, this, LeftOutWhy::PastBound));
                continue;
            }
            Err(_) => {
                gathered
                    .left_out
                    .push((own_id, this, LeftOutWhy::Unreadable));
                continue;
            }
        };
        match String::from_utf8(read) {
            Err(_) => gathered
                .left_out
                .push((own_id, this, LeftOutWhy::Unreadable)),
            Ok(text) if text.trim().is_empty() => {
                gathered.left_out.push((own_id, this, LeftOutWhy::Empty))
            }
            Ok(text) => {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("document");
                let (yaml, body) = split_frontmatter(&text);
                let front = yaml.and_then(frontmatter);
                let title = front.as_ref().and_then(|f| f.title.as_deref()).or_else(|| {
                    body.lines()
                        .find_map(|line| line.strip_prefix("# ").map(str::trim))
                });
                let title = cut(
                    title.filter(|s| !s.is_empty()).unwrap_or(stem),
                    bounds.title_bytes,
                );
                let short = |s: &String| s.len() <= PATH_BYTES_CEILING;
                let (note_type, tags, project) = front.map_or_else(Default::default, |f| {
                    (f.label.filter(short), f.tags, f.project.filter(short))
                });
                let wikilinks = if extension == "txt" {
                    Vec::new()
                } else {
                    note_links(body)
                };
                gathered.items.push(Given {
                    note_type,
                    wikilinks,
                    tags,
                    project,
                    ..Given::plain_text(own_id, this, title, text)
                });
            }
        }
    }
    Ok(gathered)
}

/// The formats whose entries stand apart: an entry is one document or none, so a kept file can be cut to the
/// entries that did not land (way 1). Every other format's landed and left-out parts are woven together in its
/// bytes, and a kept file is written from every document landed from it (way 2).
pub(crate) fn cut_by_entry(format: Format) -> bool {
    matches!(
        format,
        Format::TextFolder | Format::SlackExport | Format::LeanCorpusArchive
    )
}

/// The entries of a format cut by entry that the given items ALONE were read from: they leave the kept file (an
/// entry an item not given was read from as well stays, so the kept file reads again). `None` when
/// one of them is woven (it holds bytes the decoder counted and did not land beside an item's words): then the
/// whole file stays on way (2), since one kept row cannot hold its unlanded bytes apart from the landed ones.
pub(crate) fn entries_read(gathered: &Gathered) -> Option<BTreeSet<&str>> {
    let mut read = BTreeSet::new();
    for given in &gathered.items {
        match gathered.read_from.get(&given.own_id) {
            Some(entries) => read.extend(entries.iter().map(String::as_str)),
            None => _ = read.insert(given.own_id.as_str()),
        }
    }
    if read.iter().any(|entry| gathered.woven.contains(*entry)) {
        return None;
    }
    // A shared entry (a Slack export's `users.json`, a list) that an item NOT given was read from too stays in the
    // kept file, so the file reads again and gives that item.
    let given: BTreeSet<&str> = gathered
        .items
        .iter()
        .map(|given| given.own_id.as_str())
        .collect();
    for (_, entries) in gathered
        .read_from
        .iter()
        .filter(|(item, _)| !given.contains(item.as_str()))
    {
        for entry in entries {
            read.remove(entry.as_str());
        }
    }
    Some(read)
}

/// Way (1): a zip of the upload's entries that no given item came from, copied as they are stored (nothing is
/// inflated). No landed document's words are in it, so an erase of one reaches none of it.
pub(crate) fn left_out_archive(bytes: &[u8], given: &BTreeSet<&str>) -> Result<Vec<u8>, Refusal> {
    let unreadable = |_| {
        Refusal::new(
            words::EXPORT_UNREADABLE,
            "the archive does not read again to keep its left-out entries",
        )
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(unreadable)?;
    let mut kept = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for at in 0..archive.len() {
        let entry = archive.by_index_raw(at).map_err(unreadable)?;
        let named = entry
            .enclosed_name()
            .map(|path| path.to_string_lossy().into_owned());
        if entry.is_dir()
            || given.contains(entry.name())
            || named.is_some_and(|name| given.contains(name.as_str()))
        {
            continue;
        }
        kept.raw_copy_file(entry).map_err(unreadable)?;
    }
    Ok(kept.finish().map_err(unreadable)?.into_inner())
}

/// Keep only local note names. These are the source's words, not paths to open or row ids to follow.
pub(super) fn note_links(body: &str) -> Vec<Link> {
    const LINKS_PER_NOTE: usize = 64;
    let (mut links, _) = wikilinks_bounded(body, LINKS_PER_NOTE);
    links.retain(|link| {
        let name = &link.target;
        name.len() <= PATH_BYTES_CEILING
            && !name.contains(['\\', ':'])
            && !name.contains(char::is_control)
            && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
    });
    links
}

/// A history: one document of turns for each thread of each conversation, keyed by the source's id of the thread.
/// Named tool calls go into `found_calls`. With `import.tools.land` enabled, the run lands
/// them as inert `FOUND_CALL` rows naming the turn and tool.
// CHOICE[tools-not-landed]: arguments, results and other skips are counted but not landed here.
// NAMES[talk]: the run routes rich session parts to Talk's keeper separately from these turns.
fn history(
    format: Format,
    bytes: &[u8],
    stem: Option<&str>,
    bounds: &Bounds,
) -> Result<Gathered, Refusal> {
    let unreadable = |_| {
        Refusal::new(
            words::EXPORT_UNREADABLE,
            format!("the upload does not read as {format:?}"),
        )
    };
    let file = || match stem {
        Some(stem) if !stem.is_empty() && stem.len() <= PATH_BYTES_CEILING => {
            Ok(crate::session::history_file_of(stem, None))
        }
        _ => refuse(
            words::EXPORT_UNREADABLE,
            format!(
                "a {format:?} names its file (`file_stem`): the ids of its messages are told apart by it"
            ),
        ),
    };
    let max = if format == Format::HookTranscript {
        bounds.hook_log_bytes
    } else {
        usize::MAX
    };
    let text = text_of(bytes, max)?;
    let conversations: Vec<HistoryConversation> = match format {
        Format::ChatgptExport => {
            history::decode_chatgpt_export(text, bounds.record_bytes).map_err(unreadable)?
        }
        Format::ClaudeExport => {
            history::decode_claude_export(text, bounds.record_bytes).map_err(unreadable)?
        }
        Format::ClaudeCodeLog => {
            history::decode_claude_code_log(text, &file()?, bounds.record_bytes)
        }
        Format::CodexRollout => history::decode_codex_rollout(text, &file()?, bounds.record_bytes),
        Format::HookTranscript => {
            history::decode_hook_transcript(text, &file()?, bounds.record_bytes)
                .map_err(unreadable)?
        }
        _ => Vec::new(),
    };
    Ok(threads(conversations, bounds, &BTreeMap::new()))
}

fn count_skips(counts: &mut NotLanded, skips: &history::HistorySkips) {
    counts.tool_calls += skips.tool_calls;
    counts.tool_results += skips.tool_results;
    counts.other += skips.thinking
        + skips.system
        + skips.injected
        + skips.attachments
        + skips.empty
        + skips.duplicates
        + skips.other
        + skips.unreadable;
}

/// One document of turns for each conversation, earliest first. The speaker is as the source states it: who the
/// source says spoke on the user side (by the name `named` gives that speaker, when it gives one), else the role.
fn threads(
    mut conversations: Vec<HistoryConversation>,
    bounds: &Bounds,
    named: &BTreeMap<String, String>,
) -> Gathered {
    history::earliest_first(&mut conversations);
    let turn_of = |message: &history::HistoryMessage| {
        let role = match message.role {
            HistoryRole::User => "user",
            HistoryRole::Assistant => "assistant",
        };
        let speaker = message.said_by.as_ref().map_or_else(
            || role.to_owned(),
            |said_by| named.get(said_by).unwrap_or(said_by).clone(),
        );
        Turn {
            speaker,
            at_ms: message.at_ms.and_then(|at| i64::try_from(at).ok()),
            text: message.text.clone(),
            model: message.model.clone(),
            segment: String::new(),
        }
    };
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    for (ordinal, conversation) in conversations.into_iter().enumerate() {
        let ordinal = ordinal as u32;
        count_skips(&mut gathered.not_landed, &conversation.skipped);
        let turns: Vec<Turn> = conversation.messages.iter().map(turn_of).collect();
        if turns.is_empty() {
            gathered
                .left_out
                .push((conversation.native_id, ordinal, LeftOutWhy::Empty));
            continue;
        }
        let title = cut(
            conversation.title.as_deref().unwrap_or("conversation"),
            bounds.title_bytes,
        );
        let found: Vec<(u32, String)> = conversation
            .messages
            .iter()
            .enumerate()
            .flat_map(|(turn, message)| {
                message
                    .tools
                    .iter()
                    .map(move |tool| (turn as u32, cut(tool, bounds.title_bytes)))
            })
            .take(FOUND_CALLS_CEILING)
            .collect();
        if !found.is_empty() {
            gathered
                .found_calls
                .insert(conversation.native_id.clone(), found);
        }
        // The source's own sharing of the conversation (a channel's members, a direct message's two people).
        if conversation.sharing.is_some() {
            gathered
                .names_readers
                .insert(conversation.native_id.clone());
        }
        gathered
            .items
            .push(given_turns(conversation.native_id, ordinal, title, &turns));
    }
    gathered
}

/// A Slack workspace export as a zip archive: its JSON files read under the record bound, then the pre-ported
/// decoder. A speaker is the member's name where `users.json` names the member, else the source's own
/// `slack:<member id>`. A file that is no JSON is passed over. The members Slack shares a conversation with come
/// with it (`Gathered::names_readers`): the run decides by them (old `ingest/history/sharing.rs`: a shared
/// conversation reads to the people the source shared it with and to the importer, to nobody else).
fn slack_export(bytes: &[u8], stem: Option<&str>, bounds: &Bounds) -> Result<Gathered, Refusal> {
    let unreadable = || {
        Refusal::new(
            words::EXPORT_UNREADABLE,
            "the upload does not read as a Slack export",
        )
    };
    let mut archive = checked(bytes, bounds.archive_entries)?;
    let entries: Vec<_> = archive
        .entries()
        .iter()
        .map(|entry| (entry.path.clone(), entry.directory))
        .collect();
    let (mut files, mut decoded, mut unread) = (Vec::new(), 0u64, 0u32);
    for (at, (path, directory)) in entries.into_iter().enumerate() {
        if directory || path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let name = path.to_string_lossy().replace('\\', "/");
        let read = entry_of(
            &mut archive,
            at,
            EntryReader::Json,
            bounds.record_bytes,
            &mut decoded,
        )?
        .ok();
        let Some(text) = read.and_then(|read| String::from_utf8(read).ok()) else {
            // A list of the export (a file at its top) names its members or its conversations: read without it,
            // they would look removed, and a standing source would retract them. A day's file that does not read
            // is counted and the read is said not complete (old `ingest/history/slack.rs`: a malformed file is
            // counted on its conversation, never dropped in silence).
            if !name.contains('/') {
                return Err(unreadable());
            }
            unread += 1;
            continue;
        };
        files.push(SlackExportFile { path: name, text });
    }
    let workspace = slack::decode(
        &SlackExport {
            workspace: stem.unwrap_or("workspace").to_owned(),
            files,
        },
        bounds.record_bytes,
    )
    .map_err(|_| unreadable())?;
    let named = workspace
        .members
        .iter()
        .map(|member| (slack::said_by(&member.id), member.name.clone()))
        .collect();
    let mut gathered = threads(workspace.conversations, bounds, &named);
    // An item's own id is its conversation's id.
    (gathered.read_from, gathered.woven) = (workspace.read_from, workspace.woven);
    gathered.complete &= unread == 0 && workspace.days_complete;
    gathered.not_landed.other += unread;
    Ok(gathered)
}

/// A dropped transcript: one document of turns, or a plain document when no line holds a turn.
fn transcript(text: &str, own_id: &str, bounds: &Bounds) -> Result<Gathered, Refusal> {
    let parsed = parse_file_drop_transcript(text)
        .or_else(|_| refuse(words::EXPORT_UNREADABLE, "the transcript has no words"))?;
    let title = cut(own_id, bounds.title_bytes);
    let given = match parsed {
        TranscriptParse::Turns(parsed) => {
            let turn = |turn: &ParsedTranscriptTurn| Turn {
                speaker: turn
                    .speaker_label
                    .clone()
                    .unwrap_or_else(|| history::UNKNOWN_SPEAKER.to_owned()),
                at_ms: turn.claimed_start_ms.and_then(|at| i64::try_from(at).ok()),
                text: turn.text.clone(),
                model: None,
                segment: String::new(),
            };
            given_turns(
                own_id.to_owned(),
                0,
                title,
                &parsed.turns.iter().map(turn).collect::<Vec<_>>(),
            )
        }
        TranscriptParse::NoteFallback { text } => {
            Given::plain_text(own_id.to_owned(), 0, title, text)
        }
    };
    Ok(Gathered {
        items: vec![given],
        complete: true,
        ..Gathered::default()
    })
}

fn unreadable_format(_: crate::normalized::IngestError) -> Refusal {
    Refusal::new(
        words::EXPORT_UNREADABLE,
        "the upload does not read as its format",
    )
}

/// A source the normalisers read (a provider's conversation, a transcript): one document of turns for each thread,
/// keyed by the thread's id (the file's stem for records that name no thread); a note when it holds no turn.
fn normalized(
    source: &dyn IngestSource,
    bytes: &[u8],
    stem: Option<&str>,
    bounds: &Bounds,
) -> Result<Gathered, Refusal> {
    let input = text_of(bytes, bounds.record_bytes)?;
    let batch = source.normalize(input).map_err(unreadable_format)?;
    Ok(batch_documents(batch, input, stem, bounds))
}

fn batch_documents(
    batch: NormalizedIngestBatch,
    input: &str,
    stem: Option<&str>,
    bounds: &Bounds,
) -> Gathered {
    // Knowledge exports supply concepts instead of messages. Keep the validated document as
    // evidence; never admit the claims or resolve its resource URIs on the importer's behalf.
    if batch.records.is_empty() && !batch.claims.is_empty() {
        return single_document(
            stem.unwrap_or("knowledge"),
            input.to_owned(),
            input.as_bytes(),
            bounds,
        );
    }
    let whole = stem.unwrap_or("conversation");
    // The threads in the order the records first name them; each thread's place is looked up, not searched for.
    let mut threads: Vec<(String, Vec<Turn>)> = Vec::new();
    let mut place_of: BTreeMap<String, usize> = BTreeMap::new();
    for record in batch.records {
        let thread = record.thread_id.unwrap_or_else(|| whole.to_owned());
        let turn = Turn {
            speaker: record
                .speaker
                .unwrap_or_else(|| history::UNKNOWN_SPEAKER.to_owned()),
            at_ms: record.occurred_at.and_then(|at| i64::try_from(at).ok()),
            text: record.text,
            model: None,
            segment: String::new(),
        };
        let at = *place_of.entry(thread.clone()).or_insert_with(|| {
            threads.push((thread, Vec::new()));
            threads.len() - 1
        });
        threads[at].1.push(turn);
    }
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    for (ordinal, (thread, turns)) in threads.into_iter().enumerate() {
        let title = cut(&thread, bounds.title_bytes);
        gathered
            .items
            .push(given_turns(thread, ordinal as u32, title, &turns));
    }
    if let Some(note) = batch.note_fallback.filter(|_| gathered.items.is_empty()) {
        gathered.items.push(Given::plain_text(
            note.source_record_id,
            0,
            cut(&note.title, bounds.title_bytes),
            note.text,
        ));
    }
    gathered
}

/// A documents export: one document for each page, keyed by the page's id. An export with a blank page or a page
/// id held twice is refused whole (the old read's rule). What its registry says is not read: it stays evidence in
/// the export, never an instruction.
fn docs_export(bytes: &[u8], bounds: &Bounds) -> Result<Gathered, Refusal> {
    let unreadable = || {
        Refusal::new(
            words::EXPORT_UNREADABLE,
            "the upload does not read as a documents export",
        )
    };
    let export: DocsExport =
        serde_json::from_str(text_of(bytes, bounds.record_bytes)?).map_err(|_| unreadable())?;
    export.validate().map_err(|_| unreadable())?;
    let mut gathered = Gathered {
        complete: true,
        ..Gathered::default()
    };
    for (ordinal, page) in export.pages.into_iter().enumerate() {
        let ordinal = ordinal as u32;
        if page.text.len() > bounds.note_bytes {
            gathered
                .left_out
                .push((page.page_id, ordinal, LeftOutWhy::PastBound));
        } else {
            gathered.items.push(Given::plain_text(
                page.page_id,
                ordinal,
                cut(&page.path, bounds.title_bytes),
                page.text,
            ));
        }
    }
    Ok(gathered)
}

/// An Antigravity CLI step log (`transcript_full.jsonl`), for isolated document-only fallback.
fn antigravity(bytes: &[u8], stem: Option<&str>, bounds: &Bounds) -> Result<Gathered, Refusal> {
    let stem = match stem {
        Some(stem) if !stem.is_empty() && stem.len() <= PATH_BYTES_CEILING => stem,
        _ => {
            return refuse(
                words::EXPORT_UNREADABLE,
                "an AntigravityLog names its session (`file_stem`)",
            );
        }
    };
    let file = crate::session::history_file_of(stem, None);
    normalized(&AntigravitySource(file), bytes, Some(stem), bounds)
}
