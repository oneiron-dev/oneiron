//! Pure Lean 4 source cuts. A module is a document and each declaration, including its
//! attributes and documentation, is one segment. No elaboration or file access is needed.

use super::{
    ASSET_ENTITY_TYPE, ASSET_TEXT_ENTITY_TYPE, IngestError, IngestResult, NormalizedIngestBatch,
    NormalizedIngestEntity, NormalizedIngestRecord,
};
use crate::archive_precheck::{ArchiveBounds, ArchiveRefusal, EntryReader, check_archive};
use core_pack_api::ContentHash;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

const SOURCE_ID: &str = "lean-corpus";

/// Byte offsets are half-open in the original UTF-8, lines one-based and inclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeanDeclPart {
    pub decl_id: String,
    pub kind: &'static str,
    pub qualified_name: String,
    pub module_path: String,
    pub byte_start: usize,
    pub byte_end: usize,
    pub line_start: usize,
    pub line_end: usize,
    /// The text inside `/-- ... -/`, without surrounding whitespace.
    pub doc_comment: Option<String>,
    pub source_slice: String,
    pub content_hash: ContentHash,
}

pub use LeanDeclPart as SourceSegment;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedDocument {
    pub corpus_id: String,
    pub project_id: String,
    pub module_path: String,
    pub text: String,
    pub segments: Vec<SourceSegment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeanCorpusBatch {
    pub documents: Vec<NormalizedDocument>,
    /// Modules with declarations. Every other input counts once in `skipped_files`.
    pub total_modules: usize,
    pub total_declarations: usize,
    pub skipped_files: usize,
}

/// As for a docs export, keep both the original asset and its text-bearing segments.
impl From<LeanCorpusBatch> for NormalizedIngestBatch {
    fn from(batch: LeanCorpusBatch) -> Self {
        let mut records = Vec::with_capacity(batch.total_declarations);
        let mut entities = Vec::with_capacity(batch.total_modules + batch.total_declarations);
        for document in batch.documents {
            entities.push(NormalizedIngestEntity {
                entity_type: ASSET_ENTITY_TYPE,
                body: document.text,
            });
            for part in document.segments {
                records.push(NormalizedIngestRecord {
                    source_record_id: part.decl_id,
                    thread_id: Some(part.module_path),
                    speaker: None,
                    occurred_at: None,
                    text: part.source_slice.clone(),
                });
                entities.push(NormalizedIngestEntity {
                    entity_type: ASSET_TEXT_ENTITY_TYPE,
                    body: part.source_slice,
                });
            }
        }
        Self {
            source_id: SOURCE_ID,
            records,
            claims: Vec::new(),
            entities,
            note_fallback: None,
        }
    }
}

fn invalid(path: &str) -> IngestError {
    IngestError::InvalidDocumentField {
        source_id: SOURCE_ID,
        path: path.into(),
    }
}

fn validate_corpus(corpus_id: &str) -> IngestResult<()> {
    if corpus_id.trim().is_empty() || corpus_id.contains(char::is_control) {
        return Err(invalid("corpus_id"));
    }
    Ok(())
}

fn validate_identity(corpus_id: &str, project_id: &str) -> IngestResult<()> {
    validate_corpus(corpus_id)?;
    if crate::history::slack::entity_id_from_hex(project_id).is_none() {
        return Err(invalid("project_id"));
    }
    Ok(())
}

/// A Git tree's commit is metadata about the batch, not part of any module's identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeanCorpusZipBatch {
    pub commit: Option<String>,
    pub batch: LeanCorpusBatch,
    pub non_lean_files: usize,
}

/// Read only the archive comment, never an entry or its name. Git writes a full object id.
pub fn extract_git_archive_commit(zip_bytes: &[u8]) -> Option<String> {
    if !zip_bytes.starts_with(b"PK\x03\x04") && !zip_bytes.starts_with(b"PK\x05\x06") {
        return None;
    }
    let archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).ok()?;
    let comment = std::str::from_utf8(archive.comment()).ok()?;
    let sha = comment
        .strip_suffix("\r\n")
        .or_else(|| comment.strip_suffix('\n'))
        .unwrap_or(comment);
    (matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| sha.to_ascii_lowercase())
}

/// Check enclosure again after turning backslashes (ordinary name bytes on Unix) into separators.
pub(crate) fn archive_path(path: &Path) -> Option<String> {
    let path = path.to_str()?.replace('\\', "/");
    if path.starts_with('/') || path.split('/').any(|part| part == "..") {
        return None;
    }
    Some(path)
}

pub(crate) fn is_lean_module(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|ext| ext == "lean")
}

/// Read every Lean file or refuse the tree. A prefix names a directory to remove from
/// matching paths, not a filter: files outside it must still pass the same checks.
pub fn normalize_lean_corpus_zip(
    corpus_id: &str,
    project_id: &str,
    zip_bytes: &[u8],
    bounds: ArchiveBounds,
    max_file_bytes: usize,
    strip_prefix: Option<&str>,
) -> IngestResult<LeanCorpusZipBatch> {
    validate_identity(corpus_id, project_id)?;
    if let Some(prefix) = strip_prefix
        && (prefix.trim().is_empty()
            || prefix.starts_with('/')
            || prefix.contains("..")
            || prefix.contains('\\')
            || prefix.contains(char::is_control))
    {
        return Err(invalid("strip_prefix"));
    }
    let prefix = strip_prefix.map(|p| format!("{}/", p.trim_end_matches('/')));
    let refused = |error: ArchiveRefusal| invalid(&format!("archive: {error}"));
    let mut archive = check_archive(Cursor::new(zip_bytes), bounds).map_err(refused)?;
    if let Some(skipped) = archive.skipped().first() {
        return Err(invalid(skipped.reason.as_str()));
    }
    let mut files = Vec::new();
    let mut non_lean_files = 0;
    let mut left = super::DECODED_BYTES_CEILING;
    for at in 0..archive.entries().len() {
        let entry = &archive.entries()[at];
        if entry.directory {
            continue;
        }
        let path = archive_path(&entry.path).ok_or_else(|| invalid("archive path"))?;
        if !is_lean_module(&path) {
            non_lean_files += 1;
            continue;
        }
        let module = prefix
            .as_deref()
            .and_then(|dir| path.strip_prefix(dir))
            .unwrap_or(&path)
            .trim_start_matches('/');
        let bytes = archive
            .read_entry(at, EntryReader::Text, left.min(max_file_bytes as u64))
            .map_err(refused)?;
        left -= bytes.len() as u64;
        let text = String::from_utf8(bytes).map_err(|_| invalid(module))?;
        files.push((module.to_owned(), text));
    }
    // The checked reader owns its directory; release it before reopening for the comment.
    drop(archive);
    Ok(LeanCorpusZipBatch {
        batch: normalize_lean_corpus_tree(corpus_id, project_id, &files)?,
        commit: extract_git_archive_commit(zip_bytes),
        non_lean_files,
    })
}

/// Normalize `.lean` files in path order, using the same project id as `DocsExport`.
pub fn normalize_lean_corpus_tree(
    corpus_id: &str,
    project_id: &str,
    files: &[(String, String)],
) -> IngestResult<LeanCorpusBatch> {
    validate_identity(corpus_id, project_id)?;
    let mut modules = BTreeMap::new();
    for (path, source) in files {
        if path.ends_with(".lean") && modules.insert(path, source).is_some() {
            return Err(IngestError::DuplicateId {
                source_id: SOURCE_ID,
                kind: "module",
                id: path.clone(),
            });
        }
    }
    let mut documents = Vec::new();
    let mut total_declarations = 0;
    for (path, source) in modules {
        let segments = cut_lean_module(corpus_id, path, source)?;
        if !segments.is_empty() {
            total_declarations += segments.len();
            documents.push(NormalizedDocument {
                corpus_id: corpus_id.into(),
                project_id: project_id.into(),
                module_path: path.clone(),
                text: source.clone(),
                segments,
            });
        }
    }
    Ok(LeanCorpusBatch {
        total_modules: documents.len(),
        total_declarations,
        skipped_files: files.len() - documents.len(),
        documents,
    })
}

/// The only place that reads past a comment or string. Delimiters are ASCII: a byte
/// scan through UTF-8 can stop only at a code point boundary or at EOF.
fn block_len(input: &str) -> usize {
    let bytes = input.as_bytes();
    let mut depth = 1;
    let mut i = 2;
    while i + 1 < bytes.len() {
        match &bytes[i..i + 2] {
            b"/-" => depth += 1,
            b"-/" => depth -= 1,
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
        if depth == 0 {
            return i;
        }
    }
    bytes.len()
}

fn string_len(input: &str) -> usize {
    let mut escaped = false;
    for (i, byte) in input.bytes().enumerate().skip(1) {
        if !escaped && byte == b'"' {
            return i + 1;
        }
        escaped = !escaped && byte == b'\\';
    }
    input.len()
}

// Only called at a token boundary: primes in identifiers belong to `name_len`.
fn char_len(input: &str) -> Option<usize> {
    let mut chars = input[1..].chars();
    match chars.next()? {
        '\'' | '\n' | '\r' => return None,
        '\\' => {
            let digits = match chars.next()? {
                '\'' | '"' | '\\' | 'n' | 'r' | 't' => 0,
                'x' => 2,
                'u' => 4,
                _ => return None,
            };
            for _ in 0..digits {
                if !chars.next()?.is_ascii_hexdigit() {
                    return None;
                }
            }
        }
        _ => {}
    }
    (chars.next()? == '\'').then(|| input.len() - chars.as_str().len())
}

fn raw_string_len(input: &str) -> Option<usize> {
    let rest = &input[1..];
    let (hashes, quoted) = rest.split_at(rest.find(|c| c != '#')?);
    let body = quoted.strip_prefix('"')?;
    for (i, _) in body.match_indices('"') {
        if let Some(tail) = body[i + 1..].strip_prefix(hashes) {
            return Some(input.len() - tail.len());
        }
    }
    Some(input.len())
}

/// Dots join components of a name, but the dot before `.{u}` isn't part of it.
fn name_len(input: &str) -> usize {
    let mut quoted = false;
    let mut end = 0;
    for (i, c) in input.char_indices() {
        match c {
            '»' if quoted => quoted = false,
            _ if quoted => {}
            '«' => quoted = true,
            '.' => continue,
            '_' | '\'' | '?' | '!' | '\u{0300}'..='\u{036f}' => {}
            _ if c.is_alphanumeric() => {}
            _ => break,
        }
        end = i + c.len_utf8();
    }
    end
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    byte: usize,
    line: usize,
    column: usize,
    first: bool,
}

#[derive(Clone)]
struct Tokens<'a> {
    source: &'a str,
    byte: usize,
    line: usize,
    line_start: usize,
    last_token_line: usize,
}

impl<'a> Tokens<'a> {
    fn new(source: &'a str) -> Self {
        let byte = source.len() - source.trim_start_matches('\u{feff}').len();
        Self {
            source,
            byte,
            line: 1,
            line_start: byte,
            last_token_line: 0,
        }
    }

    fn advance(&mut self, text: &str) {
        for (i, _) in text.match_indices('\n') {
            self.line += 1;
            self.line_start = self.byte + i + 1;
        }
        self.byte += text.len();
    }

    /// Skip to the matching delimiter, using the same lexer inside attributes and priorities.
    fn balanced(&mut self, open: &str, close: &str) {
        let mut depth = 1;
        for token in self {
            if token.text == open || (open == "[" && token.text == "@[") {
                depth += 1;
            } else if token.text == close {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
        }
    }

    // Commit the lookahead only for `in` followed by a declaration on this line.
    fn inline_header(&mut self, line: usize) -> Option<(&'a str, Option<&'a str>)> {
        let mut look = self.clone();
        while let Some(token) = look.next().filter(|t| t.line == line) {
            if token.text != "in" {
                continue;
            }
            let start = look.next().filter(|t| t.line == line)?;
            let (head, doc) = look.header(start)?;
            if look.line == line && KINDS.contains(&head) {
                *self = look;
                return Some((head, doc));
            }
        }
        None
    }

    fn header(&mut self, mut token: Token<'a>) -> Option<(&'a str, Option<&'a str>)> {
        let mut doc = None;
        loop {
            match token.text {
                "@[" => self.balanced("[", "]"),
                "private" | "protected" | "noncomputable" | "partial" | "unsafe" | "local"
                | "scoped" => {}
                text if text.starts_with("/--") => {
                    doc = text.strip_prefix("/--")?.strip_suffix("-/").map(str::trim);
                }
                head => return Some((head, doc)),
            }
            token = self.next()?;
        }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut column = 0;
        loop {
            let rest = &self.source[self.byte..];
            let first = rest.chars().next()?;
            let (len, skip) = if first.is_whitespace() {
                (rest.len() - rest.trim_start().len(), true)
            } else if rest.starts_with("--") {
                (rest.find('\n').unwrap_or(rest.len()), true)
            } else if rest.starts_with("/-") {
                (block_len(rest), !rest.starts_with("/--"))
            } else if first == '"' {
                (string_len(rest), false)
            } else if first == '\''
                && let Some(len) = char_len(rest)
            {
                (len, false)
            } else if first == 'r'
                && let Some(len) = raw_string_len(rest)
            {
                (len, false)
            } else if rest.starts_with("@[") {
                (2, false)
            } else if first.is_alphanumeric() || matches!(first, '_' | '«') {
                (name_len(rest), false)
            } else {
                (first.len_utf8(), false)
            };
            let text = &rest[..len];
            if skip {
                let start = self.byte;
                self.advance(text);
                // Only whitespace at a line start sets indentation. Newlines inside
                // a block comment leave the column before the comment intact.
                if first.is_whitespace() && self.line_start >= start {
                    column = self.byte - self.line_start;
                }
                continue;
            }
            let first = self.line != self.last_token_line;
            let token = Token {
                text,
                byte: self.byte,
                line: self.line,
                column,
                first,
            };
            self.advance(text);
            self.last_token_line = self.line;
            return Some(token);
        }
    }
}

const SCOPING_COMMANDS: &[&str] = &[
    "open",
    "set_option",
    "variable",
    "universe",
    "universes",
    "include",
    "omit",
    "attribute",
    "scoped",
    "local",
];

const KINDS: &[&str] = &[
    "theorem",
    "lemma",
    "def",
    "structure",
    "inductive",
    "class",
    "instance",
    "axiom",
    "abbrev",
    "opaque",
    "example",
];

/// Each opener saves one namespace length. A section name labels its `end` only;
/// neither it nor a mutual block contributes to a declaration name.
#[derive(Default)]
struct Scopes {
    prefix: String,
    stack: Vec<usize>,
    ordinals: BTreeMap<String, usize>,
}

impl Scopes {
    fn command(&mut self, head: &str, tokens: &Tokens<'_>) {
        match head {
            "section" | "mutual" => self.stack.push(self.prefix.len()),
            "namespace" => {
                self.stack.push(self.prefix.len());
                if let Some(name) = tokens.clone().next() {
                    self.prefix.push_str(name.text);
                    self.prefix.push('.');
                }
            }
            "end" => {
                let Some(mut base) = self.stack.pop() else {
                    return;
                };
                // `end A.B` can close two nested namespaces. Conversely `end B` may
                // close just the last component of `namespace A.B`.
                if base < self.prefix.len()
                    && let Some(name) = tokens.clone().next().filter(|t| !t.first)
                    && let Some(rest) = self.prefix.trim_end_matches('.').strip_suffix(name.text)
                    && (rest.is_empty() || rest.ends_with('.'))
                {
                    while base > rest.len() {
                        base = self.stack.pop().unwrap_or(0);
                    }
                    if base < rest.len() {
                        self.stack.push(base);
                    }
                    base = rest.len();
                }
                self.prefix.truncate(base);
            }
            _ => {}
        }
    }

    fn qualified_name(&mut self, kind: &str, mut tokens: Tokens<'_>) -> Option<String> {
        if kind == "instance" {
            let mut look = tokens.clone();
            if look.next()?.text == "(" && look.next()?.text == "priority" {
                look.balanced("(", ")");
                tokens = look;
            }
        }
        let mut name = tokens.next()?.text;
        if kind == "class" && name == "inductive" {
            name = tokens.next()?.text;
        }
        if kind == "example" || (kind == "instance" && matches!(name, ":" | "(" | "[" | "{" | "⦃"))
        {
            let key = format!("{}{kind}", self.prefix);
            let count = self.ordinals.entry(key).or_default();
            *count += 1;
            return Some(format!("{}{kind}#{count}", self.prefix));
        }
        if let Some(absolute) = name.strip_prefix("_root_.") {
            return Some(absolute.into());
        }
        Some(format!("{}{name}", self.prefix))
    }
}

struct Header<'a> {
    start: Token<'a>,
    kind: &'static str,
    name: String,
    doc: Option<&'a str>,
}

impl Header<'_> {
    fn finish(
        self,
        corpus: &str,
        path: &str,
        source: &str,
        end: usize,
    ) -> IngestResult<LeanDeclPart> {
        let slice = &source[self.start.byte..end];
        Ok(LeanDeclPart {
            decl_id: declaration_id(corpus, path, &self.name, slice)?,
            kind: self.kind,
            qualified_name: self.name,
            module_path: path.into(),
            byte_start: self.start.byte,
            byte_end: end,
            line_start: self.start.line,
            line_end: self.start.line + slice.matches('\n').count(),
            doc_comment: self.doc.map(str::to_owned),
            source_slice: slice.into(),
            content_hash: ContentHash::of(slice.as_bytes()),
        })
    }
}

/// Cut at command heads, not at words inside a term. Ranges run from the first
/// prefix token to the end of the last token, without adjacent whitespace or comments.
pub fn cut_lean_module(
    corpus_id: &str,
    module_path: &str,
    source: &str,
) -> IngestResult<Vec<LeanDeclPart>> {
    validate_corpus(corpus_id)?;
    if module_path.trim().is_empty() {
        return Err(invalid("module_path"));
    }
    let mut tokens = Tokens::new(source);
    let mut scopes = Scopes::default();
    let mut parts = Vec::new();
    let mut open: Option<Header> = None;
    let end = loop {
        let end = tokens.byte;
        let Some(start) = tokens.next() else {
            break end;
        };
        if !start.first || open.as_ref().is_some_and(|h| start.column > h.start.column) {
            continue;
        }
        let scoped = SCOPING_COMMANDS.contains(&start.text);
        let inline = if scoped {
            tokens.inline_header(start.line)
        } else {
            None
        };
        let Some((head, doc)) = inline.or_else(|| tokens.header(start)) else {
            break end;
        };
        let kind = KINDS.iter().copied().find(|&k| k == head);
        if kind.is_none()
            && !scoped
            && !SCOPING_COMMANDS.contains(&head)
            && !matches!(
                head,
                "namespace"
                    | "section"
                    | "mutual"
                    | "end"
                    | "import"
                    | "export"
                    | "notation"
                    | "infix"
                    | "infixl"
                    | "infixr"
                    | "prefix"
                    | "postfix"
                    | "syntax"
                    | "macro"
                    | "macro_rules"
                    | "elab"
                    | "elab_rules"
                    | "alias"
                    | "initialize"
                    | "builtin_initialize"
                    | "declare_syntax_cat"
                    | "unif_hint"
                    | "gen_injective_theorems"
                    | "#"
            )
        {
            continue;
        }
        if let Some(previous) = open.take() {
            parts.push(previous.finish(corpus_id, module_path, source, end)?);
        }
        if let Some(kind) = kind {
            if let Some(name) = scopes.qualified_name(kind, tokens.clone()) {
                open = Some(Header {
                    start,
                    kind,
                    name,
                    doc,
                });
            }
        } else {
            scopes.command(head, &tokens);
        }
    };
    if let Some(last) = open {
        parts.push(last.finish(corpus_id, module_path, source, end)?);
    }
    Ok(parts)
}

/// The same length framing as `docs_extraction_id`. The last field is the original
/// bytes at `byte_start..byte_end`: an equal-length edit changes the id, moving an
/// unchanged declaration down the file does not.
fn declaration_id(corpus: &str, path: &str, name: &str, slice: &str) -> IngestResult<String> {
    let mut hash = Sha256::new();
    for field in ["lean-decl:v1", corpus, path, name, slice] {
        hash.update(&(field.len() as u64).to_be_bytes())?;
        hash.update(field.as_bytes())?;
    }
    Ok(hash.finish())
}

// SHA-256 (FIPS 180-4 §§5, 6.2), adapted from pack-local-inference's
// weights_difference.rs. The pack API's ContentHash is BLAKE3, not SHA-256.
struct Sha256 {
    state: [u32; 8],
    tail: [u8; 64],
    bytes: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            tail: [0; 64],
            bytes: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) -> IngestResult<()> {
        if data.len() as u64 > u64::MAX / 8 - self.bytes {
            return Err(invalid("declaration length"));
        }
        let used = self.bytes as usize % 64;
        self.bytes += data.len() as u64;
        if used != 0 {
            let take = (64 - used).min(data.len());
            self.tail[used..used + take].copy_from_slice(&data[..take]);
            if used + take < 64 {
                return Ok(());
            }
            compress(&mut self.state, &self.tail);
            data = &data[take..];
        }
        let (blocks, rest) = data.as_chunks::<64>();
        for block in blocks {
            compress(&mut self.state, block);
        }
        self.tail[..rest.len()].copy_from_slice(rest);
        Ok(())
    }

    fn finish(mut self) -> String {
        let used = self.bytes as usize % 64;
        self.tail[used] = 0x80;
        self.tail[used + 1..].fill(0);
        if used >= 56 {
            compress(&mut self.state, &self.tail);
            self.tail.fill(0);
        }
        self.tail[56..].copy_from_slice(&(self.bytes * 8).to_be_bytes());
        compress(&mut self.state, &self.tail);
        core_pack_api::base::hex::encode(self.state.map(u32::to_be_bytes).as_flattened())
    }
}

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut words = [0u32; 64];
    for (word, &bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(bytes);
    }
    for i in 16..64 {
        let x = words[i - 15];
        let y = words[i - 2];
        let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        words[i] = words[i - 16]
            .wrapping_add(s0)
            .wrapping_add(words[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for (k, word) in K.into_iter().zip(words) {
        let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let choice = (e & f) ^ (!e & g);
        let t1 = h
            .wrapping_add(sum1)
            .wrapping_add(choice)
            .wrapping_add(k)
            .wrapping_add(word);
        let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let t2 = sum0.wrapping_add(majority);
        [a, b, c, d, e, f, g, h] = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
    }
    for (word, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *word = word.wrapping_add(value);
    }
}
